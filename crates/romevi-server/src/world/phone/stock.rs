// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The stock apps on a player's phone: shown, taken or hidden (the server's switches
//! `phone_contacts` and `phone_app_<app>`, then what resources set for one player), their dot and
//! whether they are greyed out; the parts the server fills in place of some (`parts`,
//! `stories`); and the whole setup a game is sent.

use std::collections::BTreeMap;

use romevi_session::phone::{
    self, App, CONTACTS, GALLERY, Icon, MAX_APPS, Rows, Screen, Setup, Target,
};

use super::{INVALID, Phone, Refused, Registry, UNSUPPORTED, empty};

/// The switch of the stock Contacts app: on, the server's contacts stand in its place
/// (empty without any); off, it is hidden.
pub(crate) const CONTACTS_SWITCH: &str = "phone_contacts";

/// The switches of the other stock apps, and each one's word: off, the app is hidden.
pub(crate) const APP_SWITCHES: [(&str, &str); 13] = [
    ("phone_app_messages", "messages"),
    ("phone_app_vehicles", "vehicles"),
    ("phone_app_taxi", "taxi"),
    ("phone_app_camera", "camera"),
    ("phone_app_payments", "payments"),
    ("phone_app_fitness", "fitness"),
    ("phone_app_gallery", "gallery"),
    ("phone_app_photos", "photos"),
    ("phone_app_news", "news"),
    ("phone_app_weather", "weather"),
    ("phone_app_realestate", "realestate"),
    ("phone_app_video", "video"),
    ("phone_app_settings", "settings"),
];

/// What a stock app is on a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// As the game has it.
    Shown,
    /// Its tile is there; opening it opens nothing, and resources hear it.
    Taken,
    /// No tile.
    Hidden,
}

impl Mode {
    pub(crate) fn parse(word: &str) -> Option<Mode> {
        match word {
            "shown" => Some(Mode::Shown),
            "taken" => Some(Mode::Taken),
            "hidden" => Some(Mode::Hidden),
            _ => None,
        }
    }

    pub(crate) fn word(self) -> &'static str {
        match self {
            Mode::Shown => "shown",
            Mode::Taken => "taken",
            Mode::Hidden => "hidden",
        }
    }
}

/// The server's switches for the stock apps, for every player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Defaults {
    /// `phone_contacts`: taken when on (the stock Contacts is never shown), hidden when off.
    pub contacts: Mode,
    /// The apps whose `phone_app_<app>` is off: hidden.
    pub apps: BTreeMap<String, Mode>,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            contacts: Mode::Taken,
            apps: BTreeMap::new(),
        }
    }
}

impl Defaults {
    /// The switches as the server holds them now (`switch`: a switch's value, none when unset).
    pub(crate) fn read(switch: impl Fn(&str) -> Option<bool>) -> Defaults {
        let mut defaults = Defaults::default();
        if switch(CONTACTS_SWITCH) == Some(false) {
            defaults.contacts = Mode::Hidden;
        }
        for (name, word) in APP_SWITCHES {
            if switch(name) == Some(false) {
                defaults.apps.insert(word.to_owned(), Mode::Hidden);
            }
        }
        defaults
    }
}

/// The parts the server fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    Contacts,
    Messages,
    News,
    Gallery,
}

impl Part {
    /// The stock app it shows in place of.
    pub(crate) fn stock(self) -> &'static str {
        match self {
            Part::Contacts => CONTACTS,
            Part::Messages => "messages",
            Part::News => "news",
            Part::Gallery => GALLERY,
        }
    }

    const ALL: [Part; 4] = [Part::Contacts, Part::Messages, Part::News, Part::Gallery];
}

impl Phone {
    pub(super) fn active(&self, part: Part) -> bool {
        match part {
            Part::Contacts => self.contacts.active(),
            Part::Messages => self.messages.active(),
            Part::News => self.news.active(),
            Part::Gallery => self.gallery.active(),
        }
    }

    /// How many parts show now.
    pub(super) fn parts_shown(&self) -> usize {
        Part::ALL.into_iter().filter(|p| self.active(*p)).count()
    }

    /// Whether a part with content shows in place of stock app `word`.
    pub(super) fn shows_part_of(&self, word: &str) -> bool {
        Part::ALL
            .into_iter()
            .any(|part| part.stock() == word && self.active(part))
    }

    /// The part whose app has id `id`.
    pub(super) fn part_of(&self, id: u32) -> Option<Part> {
        self.part_ids
            .iter()
            .find(|(_, app)| **app == id)
            .map(|(part, _)| *part)
    }

    pub(super) fn clear(&mut self, part: Part) {
        match part {
            Part::Contacts => self.contacts = Default::default(),
            Part::Messages => self.messages = Default::default(),
            Part::News => self.news = Default::default(),
            Part::Gallery => self.gallery = Default::default(),
        }
        self.fillers.remove(&part);
    }

    /// The app part `part` shows as: its content, or the empty look without any.
    pub(super) fn part_app(&self, part: Part, id: u32) -> App {
        let list = |label: &str, rows: Rows| {
            Screen::Settings(if self.active(part) {
                rows
            } else {
                empty::rows(part, label)
            })
        };
        let (label, screen, badge) = match part {
            Part::Contacts => (
                self.contacts.label(),
                list(&self.contacts.label(), self.contacts.rows()),
                self.contacts.call.as_ref().is_some_and(|c| c.ringing),
            ),
            Part::Messages => (
                self.messages.label(),
                list(&self.messages.label(), self.messages.rows()),
                self.messages.unread(),
            ),
            Part::News => (
                self.news.label(),
                list(&self.news.label(), self.news.rows()),
                false,
            ),
            Part::Gallery => {
                let filler = self.fillers.get(&part).cloned().unwrap_or_default();
                let albums = self
                    .gallery
                    .albums(|name| self.pictures.wire_name(&filler, name));
                (self.gallery.label(), Screen::Gallery(albums), false)
            }
        };
        App {
            id,
            label: super::parts::fit(&label)
                .chars()
                .take(phone::MAX_LABEL)
                .collect(),
            icon: Some(Icon::Stock(part.stock().to_owned())),
            screen,
            badge,
        }
    }

    /// The mode of stock app `word` on this phone.
    fn mode(&self, word: &str, defaults: &Defaults) -> Mode {
        let set = self.modes.get(word).map(|(_, mode)| *mode);
        if word == CONTACTS {
            return match set.unwrap_or(defaults.contacts) {
                Mode::Shown => Mode::Taken,
                mode => mode,
            };
        }
        set.or_else(|| defaults.apps.get(word).copied())
            .unwrap_or(Mode::Shown)
    }

    /// The whole of what the phone shows of the server.
    pub(super) fn setup(&self, defaults: &Defaults) -> Setup {
        let mut setup = Setup::default();
        for part in Part::ALL {
            let shows = self.active(part) && !self.listed(part.stock());
            if let (true, Some(id)) = (shows, self.part_ids.get(&part)) {
                setup.apps.push(self.part_app(part, *id));
            }
        }
        setup.apps.extend(self.stock_lists());
        setup.apps.extend(self.resource_apps());
        setup.apps.truncate(MAX_APPS);
        let empty = self.show_empty(&mut setup, defaults);
        for word in phone::STOCK_APPS {
            let replaced = self.listed(word)
                || Part::ALL
                    .into_iter()
                    .any(|p| p.stock() == word && (self.active(p) || empty.contains(&p)));
            match self.mode(word, defaults) {
                _ if replaced => setup.hidden.push(word.to_owned()),
                Mode::Hidden => setup.hidden.push(word.to_owned()),
                Mode::Taken => setup.taken.push(word.to_owned()),
                Mode::Shown => {}
            }
        }
        setup.badges = self.badges.keys().cloned().collect();
        setup.disabled = self.disabled.keys().cloned().collect();
        setup
    }
}

/// What a resource sets of one stock app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum StockChange {
    /// A mode, or none: the server's setting again.
    Mode(Option<Mode>),
    Badge(bool),
    Enabled(bool),
}

impl Registry {
    /// `resource` sets something of stock app `word` on `player`'s phone.
    pub(crate) fn stock(
        &mut self,
        player: u64,
        resource: &str,
        word: &str,
        change: StockChange,
    ) -> Result<(), Refused> {
        if !phone::is_stock(word) {
            return Err(INVALID);
        }
        let phone = self.phone(player)?;
        let owned = |resource: &str| resource.to_owned();
        match change {
            StockChange::Mode(Some(Mode::Shown)) if word == CONTACTS => return Err(UNSUPPORTED),
            StockChange::Mode(Some(mode)) => {
                phone.modes.insert(word.to_owned(), (owned(resource), mode));
            }
            StockChange::Mode(None) => {
                phone.modes.remove(word);
            }
            StockChange::Badge(on) => toggle(&mut phone.badges, word, resource, on),
            StockChange::Enabled(on) => toggle(&mut phone.disabled, word, resource, !on),
        }
        Ok(())
    }

    /// What stock app `word` is on `player`'s phone.
    pub(crate) fn stock_mode(&self, player: u64, word: &str, defaults: &Defaults) -> Option<Mode> {
        let phone = self.phones.get(&player)?;
        phone::is_stock(word).then(|| phone.mode(word, defaults))
    }

    /// Whether stock app `word` is greyed out on `player`'s phone.
    pub(crate) fn stock_enabled(&self, player: u64, word: &str) -> bool {
        self.phones
            .get(&player)
            .is_some_and(|phone| !phone.disabled.contains_key(word))
    }

    /// Whether `target` is open on `player`'s phone: a part's app reads as its stock app.
    pub(crate) fn open_word(&self, player: u64) -> Option<Result<u32, String>> {
        let phone = self.phones.get(&player)?;
        match phone.open.clone()? {
            Target::App(id) if let Some(app) = phone.list_app(id) => Some(match app {
                Target::Stock(word) => Err(word),
                Target::App(id) => Ok(id),
            }),
            Target::App(id) => Some(match phone.part_of(id) {
                Some(part) => Err(part.stock().to_owned()),
                None => Ok(id),
            }),
            Target::Stock(word) => Some(Err(word)),
        }
    }
}

fn toggle(map: &mut BTreeMap<String, String>, word: &str, resource: &str, on: bool) {
    if on {
        map.insert(word.to_owned(), resource.to_owned());
    } else {
        map.remove(word);
    }
}
