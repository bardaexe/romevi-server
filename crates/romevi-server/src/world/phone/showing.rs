// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The apps that show something of their own, as each player's game is told of them
//! ([`romevi_session::phone::apps`]): which there are, the view of the one that is open, and
//! whose phone it is. Only a game that said it knows them is sent any of it; every game has their
//! tiles in its setup.

use romevi_session::gameui::clean;
use romevi_session::packet::ToClient;
use romevi_session::phone::apps::{
    Content, MAX_OWNER, MAX_PAGE_MESSAGE, MAX_PATH, MAX_TABS, Owner, Shown, Tell, View,
};
use romevi_session::phone::{App, Icon, MAX_LABEL, Screen, Target};
use serde::Deserialize;

use super::parts::{fit, named};
use super::views::Place;
use super::{GONE, INVALID, LIMIT, Phone, Refused, Registry, TOO_LARGE, UNSUPPORTED, old_look};

/// The line a list app has for the player to write in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct InputSpec {
    pub hint: String,
    pub button: String,
}

/// What makes an app a list app.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct ListSpec {
    /// Over the list; empty: the app's label.
    pub title: String,
    pub tabs: Vec<String>,
    pub input: Option<InputSpec>,
    pub empty: String,
}

/// What makes an app a page of its resource.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct PageSpec {
    pub page: String,
    pub sideways: bool,
    pub keyboard: bool,
    pub cursor: bool,
}

impl ListSpec {
    pub(super) fn checked(&self) -> Result<(), Refused> {
        use romevi_session::phone::MAX_TEXT;
        use romevi_session::phone::apps::MAX_NOTE;
        if self.tabs.len() > MAX_TABS {
            return Err(LIMIT);
        }
        let input = self
            .input
            .as_ref()
            .is_none_or(|input| named(&input.hint, MAX_NOTE) && named(&input.button, MAX_NOTE));
        let holds = input
            && self.title.len() <= MAX_TEXT
            && self.empty.len() <= MAX_TEXT
            && self.tabs.iter().all(|tab| named(tab, MAX_NOTE));
        if holds { Ok(()) } else { Err(INVALID) }
    }
}

impl PageSpec {
    pub(super) fn checked(&self) -> Result<(), Refused> {
        if named(&self.page, MAX_PATH) {
            Ok(())
        } else {
            Err(INVALID)
        }
    }
}

/// Whose phone it is, as a resource says it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct OwnerSpec {
    pub name: Option<String>,
    /// A picture's name (`phone:SetPicture`).
    pub picture: Option<String>,
}

/// The apps' side of one phone: what the game can show and what it was told.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// Whether the game shows these apps; none before it said.
    pub(super) shows: Option<bool>,
    apps: Vec<Shown>,
    view: Option<View>,
    owner: Option<Owner>,
}

/// The highest number a badge shows; past it a plus stands behind it. The game keeps every label
/// it was given, so a number that counts up without end would fill its room for them.
const MOST_BADGE: u32 = 9;

/// An app's label with the number of its badge.
pub(super) fn numbered(label: &str, number: u32) -> String {
    let full = if number > MOST_BADGE {
        format!("{label} ({MOST_BADGE}+)")
    } else {
        format!("{label} ({number})")
    };
    if number == 0 || full.len() > MAX_LABEL {
        label.to_owned()
    } else {
        full
    }
}

impl Phone {
    /// Whether the player's game shows the apps with a page or a list of their own.
    pub(super) fn shows_apps(&self) -> bool {
        self.told.shows == Some(true)
    }

    /// The tiles of the lists that stand in for stock apps.
    pub(super) fn stock_lists(&self) -> Vec<App> {
        let words = self.listed_words();
        words
            .filter_map(|word| {
                let tile = *self.stock_tiles.get(word)?;
                let app = Target::Stock(word.to_owned());
                let ringing = word == romevi_session::phone::CONTACTS
                    && self.contacts.call.as_ref().is_some_and(|call| call.ringing);
                Some(App {
                    id: tile,
                    label: clean(&fit(&self.list_title(&app)), MAX_LABEL),
                    icon: Some(Icon::Stock(word.to_owned())),
                    screen: self.old_screen(tile, &app),
                    badge: ringing
                        || (word == "messages" && self.messages.unread())
                        || self
                            .entries
                            .iter()
                            .any(|e| e.app == app && e.seen() && e.spec.dot),
                })
            })
            .collect()
    }

    /// What a game that cannot show list app `app` shows of it; nothing for one that can.
    pub(super) fn old_screen(&self, tile: u32, app: &Target) -> Screen {
        if self.shows_apps() {
            return Screen::None;
        }
        let here = self.place.clone().filter(|place| place.tile == tile);
        let place = here.unwrap_or(Place {
            tile,
            app: app.clone(),
            serial: 0,
            tab: 0,
            part: 0,
            entry: None,
        });
        Screen::Settings(old_look::rows(&self.view(&place, old_look::ROOM)))
    }

    /// The apps that show something of their own.
    fn shown_apps(&self) -> Vec<Shown> {
        let lists = self.listed_words().filter_map(|word| {
            Some(Shown {
                app: *self.stock_tiles.get(word)?,
                content: Content::List,
            })
        });
        let own = self.apps.iter().filter_map(|owned| {
            let content = match (&owned.spec.page, &owned.spec.list) {
                (Some(page), _) => Content::Page {
                    resource: owned.resource.clone(),
                    page: page.page.clone(),
                    sideways: page.sideways,
                    keyboard: page.keyboard,
                    cursor: page.cursor,
                },
                (None, Some(_)) => Content::List,
                (None, None) => return None,
            };
            Some(Shown {
                app: owned.id,
                content,
            })
        });
        lists.chain(own).collect()
    }

    fn owner_now(&self) -> Owner {
        let set = self.owner.as_ref();
        let name = set.and_then(|(_, owner)| owner.name.as_deref());
        Owner {
            name: clean(name.unwrap_or(&self.name), MAX_OWNER),
            picture: set.and_then(|(resource, owner)| {
                self.pictures.wire_name(resource, owner.picture.as_deref()?)
            }),
        }
    }

    /// The player is no longer in a list app that is gone from the phone.
    pub(super) fn leave_gone(&mut self) {
        let gone = |place: &Place| self.list_app(place.tile).is_none();
        if self.place.as_ref().is_some_and(gone) {
            self.place = None;
            self.open = None;
        }
    }

    /// What changed of it since the game was told last.
    pub(super) fn untold(&mut self) -> Vec<ToClient> {
        let mut out = Vec::new();
        if !self.shows_apps() {
            return out;
        }
        let apps = self.shown_apps();
        if self.told.apps != apps {
            self.told.apps.clone_from(&apps);
            out.push(ToClient::PhoneApps { apps });
        }
        let owner = self.owner_now();
        if self.told.owner.as_ref() != Some(&owner) {
            self.told.owner = Some(owner.clone());
            out.push(ToClient::PhoneOwner(owner));
        }
        let view = self.view_now();
        if self.told.view != view {
            self.told.view.clone_from(&view);
            out.extend(view.map(ToClient::PhoneView));
        }
        out
    }
}

impl Registry {
    /// `player`'s game knows these apps, and shows them or not.
    pub(crate) fn supports_apps(&mut self, player: u64, shows: bool) {
        if let Some(phone) = self.phones.get_mut(&player) {
            phone.told = Told {
                shows: Some(shows),
                ..Told::default()
            };
        }
    }

    /// `resource` says whose phone `player`'s is; none: the player's own name and portrait.
    pub(crate) fn set_owner(
        &mut self,
        player: u64,
        resource: &str,
        owner: Option<OwnerSpec>,
    ) -> Result<(), Refused> {
        let phone = self.phone(player)?;
        if let Some(name) = owner.as_ref().and_then(|owner| owner.name.as_deref())
            && !named(name, MAX_OWNER)
        {
            return Err(INVALID);
        }
        phone.owner = owner.map(|owner| (resource.to_owned(), owner));
        Ok(())
    }

    /// The title of the list that stands in for stock app `word`; none: its own name.
    pub(crate) fn set_stock_title(
        &mut self,
        player: u64,
        resource: &str,
        word: &str,
        title: Option<String>,
    ) -> Result<(), Refused> {
        let phone = self.phone(player)?;
        match title {
            Some(title) if !named(&title, MAX_LABEL) => return Err(INVALID),
            Some(title) => phone
                .stock_titles
                .insert(word.to_owned(), (resource.to_owned(), title)),
            None => phone.stock_titles.remove(word),
        };
        Ok(())
    }

    /// The number of the app `resource` names on `player`'s phone: its own, or the list that
    /// stands in for a stock app.
    fn tile_of(&self, player: u64, resource: &str, app: &Target) -> Option<u32> {
        let phone = self.phones.get(&player)?;
        match app {
            Target::App(id) => phone
                .apps
                .iter()
                .any(|owned| owned.id == *id && owned.resource == resource)
                .then_some(*id),
            Target::Stock(word) => phone
                .listed(word)
                .then(|| phone.stock_tiles.get(word).copied())
                .flatten(),
        }
    }

    /// `player`'s game is told something for the app `resource` names; `tell` makes the word from
    /// the app's number.
    pub(crate) fn tell_app(
        &mut self,
        player: u64,
        resource: &str,
        app: &Target,
        tell: impl FnOnce(u32) -> Tell,
    ) -> Result<(), Refused> {
        let tile = self.tile_of(player, resource, app).ok_or(GONE)?;
        if !self.phone(player)?.shows_apps() {
            return Err(UNSUPPORTED);
        }
        let tell = tell(tile);
        if let Tell::Message { data, .. } = &tell {
            let size = serde_json::to_vec(data).map_or(usize::MAX, |bytes| bytes.len());
            if size > MAX_PAGE_MESSAGE {
                return Err(TOO_LARGE);
            }
        }
        self.packets.push((player, ToClient::PhoneApp { tell }));
        Ok(())
    }

    /// The packets for the games, oldest first.
    pub(crate) fn take_packets(&mut self) -> Vec<(u64, ToClient)> {
        std::mem::take(&mut self.packets)
    }
}
