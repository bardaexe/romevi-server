// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entries resources put in a player's phone apps: in the stock apps the server can stand in
//! for ([`ENTRY_APPS`]) and in the list apps of their own. Each is its resource's, under a number
//! of the server's; what a script keeps with it (its id, its `data`, its functions) stays in the
//! script (`romevi-script`'s `api/phoneentries.lua`).

use romevi_session::phone::apps::{MAX_LONG_TEXT, MAX_NOTE, MAX_PATH};
use romevi_session::phone::{MAX_APPS, MAX_PICTURE_NAME, MAX_TEXT, Target};
use serde::Deserialize;

use super::{GONE, INVALID, LIMIT, Phone, Refused, Registry, UNSUPPORTED};

/// The stock apps that take entries: with one, the server's own app stands in the stock app's
/// place. The camera, the Gallery, the videos and the settings hold nothing a list could show.
pub(crate) const ENTRY_APPS: [&str; 10] = [
    "messages",
    "contacts",
    "news",
    "photos",
    "payments",
    "taxi",
    "vehicles",
    "realestate",
    "weather",
    "fitness",
];
/// The most entries one resource has in one app of a player, and in all of them.
pub(crate) const MAX_ENTRIES_APP: usize = 100;
pub(crate) const MAX_ENTRIES: usize = 300;
/// The most options of an entry, and the most messages it keeps (the oldest go first).
pub(crate) const MAX_OPTIONS: usize = 12;
pub(crate) const MAX_LINES: usize = 50;

/// One thing the player can choose in an entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct OptionSpec {
    pub label: String,
    pub text: String,
    pub disabled: bool,
    /// Choosing it is a call: resources hear that too.
    pub call: bool,
    /// Its script says for each player whether it is there ([`Entry::allowed`]).
    pub asks: bool,
}

/// One message of an entry: the player's own (`mine`) or the other side's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct Line {
    pub mine: bool,
    pub text: String,
    /// When, in the script's words.
    pub note: String,
}

/// An entry as a script describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct EntrySpec {
    pub label: String,
    pub text: String,
    pub note: String,
    /// The words it opens with: an article.
    pub body: String,
    /// A picture's name (`phone:SetPicture`), or with `file` one of the resource's page files.
    pub picture: Option<String>,
    pub file: bool,
    pub button: String,
    pub dot: bool,
    pub disabled: bool,
    pub asks: bool,
    /// The player can write in it, and ask for it to be deleted.
    pub write: bool,
    pub delete: bool,
    /// The tab it is in, from 1; 0: every tab.
    pub tab: u32,
    /// Lower stands higher; entries of one order stand as they were added.
    pub order: i32,
    pub options: Vec<OptionSpec>,
    pub messages: Vec<Line>,
}

/// An entry in a player's phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) token: u32,
    pub(super) resource: String,
    pub(super) app: Target,
    pub(super) spec: EntrySpec,
    /// What its script last said of it and of its options, where they ask.
    pub(super) allowed: bool,
    pub(super) options_allowed: Vec<bool>,
}

fn words(text: &str, least: usize, most: usize) -> bool {
    (least..=most).contains(&text.len()) && !text.chars().any(|c| c.is_control() && c != '\n')
}

impl Line {
    fn holds(&self) -> bool {
        words(&self.text, 1, MAX_LONG_TEXT) && words(&self.note, 0, MAX_NOTE)
    }
}

impl EntrySpec {
    fn checked(&self) -> Result<(), Refused> {
        if self.options.len() > MAX_OPTIONS || self.messages.len() > MAX_LINES {
            return Err(LIMIT);
        }
        let longest_picture = if self.file {
            MAX_PATH
        } else {
            MAX_PICTURE_NAME
        };
        let holds = words(&self.label, 1, MAX_TEXT)
            && words(&self.text, 0, MAX_LONG_TEXT)
            && words(&self.body, 0, MAX_LONG_TEXT)
            && words(&self.note, 0, MAX_NOTE)
            && words(&self.button, 0, MAX_NOTE)
            && self
                .picture
                .as_ref()
                .is_none_or(|name| words(name, 1, longest_picture))
            && self
                .options
                .iter()
                .all(|o| words(&o.label, 1, MAX_TEXT) && words(&o.text, 0, MAX_TEXT))
            && self.messages.iter().all(Line::holds);
        if holds { Ok(()) } else { Err(INVALID) }
    }
}

impl Entry {
    /// Whether the player sees it.
    pub(super) fn seen(&self) -> bool {
        !self.spec.asks || self.allowed
    }

    /// Whether the player sees its option `at`.
    pub(super) fn option_seen(&self, at: usize) -> bool {
        self.spec.options.get(at).is_some_and(|option| {
            !option.asks || self.options_allowed.get(at).copied().unwrap_or(false)
        })
    }

    /// Whether choosing it opens it: it has something to show or to choose.
    pub(super) fn opens(&self) -> bool {
        let spec = &self.spec;
        !spec.options.is_empty()
            || !spec.messages.is_empty()
            || !spec.body.is_empty()
            || spec.write
            || spec.delete
    }

    /// Nothing its script said of it holds any more: it is asked again.
    pub(super) fn ask_again(&mut self) {
        self.allowed = false;
        self.options_allowed.clear();
    }
}

impl Phone {
    /// Whether the server's list stands in stock app `word`'s place.
    pub(super) fn listed(&self, word: &str) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(&entry.app, Target::Stock(app) if app == word))
    }

    /// The stock apps the server's lists stand in for, in the order of the home screen.
    pub(super) fn listed_words(&self) -> impl Iterator<Item = &'static str> + '_ {
        romevi_session::phone::STOCK_APPS
            .into_iter()
            .filter(move |word| self.listed(word))
    }

    /// How many of the phone's places for apps are taken: a part shown both ways has one.
    pub(super) fn places_taken(&self) -> usize {
        let beside = self
            .listed_words()
            .filter(|word| !self.shows_part_of(word))
            .count();
        self.apps.len() + self.parts_shown() + beside
    }
}

impl Registry {
    /// A new entry of `resource` in `app` of `player`'s phone: its number.
    pub(crate) fn add_entry(
        &mut self,
        on: bool,
        player: u64,
        resource: &str,
        app: Target,
        spec: EntrySpec,
    ) -> Result<u32, Refused> {
        self.supported(on, player)?;
        spec.checked()?;
        let (token, tile) = (self.fresh_id(), self.fresh_id());
        let phone = self.phone(player)?;
        match &app {
            Target::Stock(word) if !ENTRY_APPS.contains(&word.as_str()) => return Err(UNSUPPORTED),
            Target::Stock(word) => {
                let shown = phone.listed(word) || phone.shows_part_of(word);
                if !shown && phone.places_taken() >= MAX_APPS {
                    return Err(LIMIT);
                }
                phone.stock_tiles.entry(word.clone()).or_insert(tile);
            }
            Target::App(id) => {
                let owned = phone.apps.iter().find(|owned| owned.id == *id);
                let owned = owned
                    .filter(|owned| owned.resource == resource)
                    .ok_or(GONE)?;
                if owned.spec.list.is_none() {
                    return Err(INVALID);
                }
            }
        }
        let ours = phone.entries.iter().filter(|e| e.resource == resource);
        let (all, here) = ours.fold((0, 0), |(all, here), entry| {
            (all + 1, here + usize::from(entry.app == app))
        });
        if all >= MAX_ENTRIES || here >= MAX_ENTRIES_APP {
            return Err(LIMIT);
        }
        phone.entries.push(Entry {
            token,
            resource: resource.to_owned(),
            app,
            spec,
            allowed: false,
            options_allowed: Vec::new(),
        });
        Ok(token)
    }

    /// `resource`'s entry `token`, whoever's phone it is in.
    fn entry(&mut self, resource: &str, token: u32) -> Option<&mut Entry> {
        self.phones.values_mut().find_map(|phone| {
            phone
                .entries
                .iter_mut()
                .find(|entry| entry.token == token && entry.resource == resource)
        })
    }

    /// `resource`'s entry `token` described anew.
    pub(crate) fn set_entry(
        &mut self,
        resource: &str,
        token: u32,
        spec: EntrySpec,
    ) -> Result<(), Refused> {
        spec.checked()?;
        self.entry(resource, token).ok_or(GONE)?.spec = spec;
        Ok(())
    }

    /// `resource`'s entry `token` taken out. False when it was not there.
    pub(crate) fn remove_entry(&mut self, resource: &str, token: u32) -> bool {
        self.phones.values_mut().any(|phone| {
            let before = phone.entries.len();
            phone
                .entries
                .retain(|entry| entry.token != token || entry.resource != resource);
            phone.entries.len() < before
        })
    }

    /// One more message at the end of `resource`'s entry `token`.
    pub(crate) fn add_line(
        &mut self,
        resource: &str,
        token: u32,
        line: Line,
    ) -> Result<(), Refused> {
        let entry = self.entry(resource, token).ok_or(GONE)?;
        if !line.holds() {
            return Err(INVALID);
        }
        entry.spec.messages.push(line);
        let over = entry.spec.messages.len().saturating_sub(MAX_LINES);
        entry.spec.messages.drain(..over);
        Ok(())
    }

    /// What `resource`'s script says of its entry `token`: whether the player sees it, and each
    /// of its options.
    pub(crate) fn allow_entry(
        &mut self,
        resource: &str,
        token: u32,
        allowed: bool,
        options: Vec<bool>,
    ) {
        if let Some(entry) = self.entry(resource, token) {
            entry.allowed = allowed;
            entry.options_allowed = options;
        }
    }
}
