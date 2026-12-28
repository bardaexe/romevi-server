// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each player's phone: the apps resources put in it, their pictures, and the setup each game
//! was sent.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use romevi_session::Order;
use romevi_session::packet::ToClient;
use romevi_session::phone::{
    self, Album, App, Icon, MAX_APPS, Picture, Rows, Screen, Setup, Support, Target,
};
use serde::Deserialize;

use super::entries::Entry;
use super::showing::{self, Told};
use super::views::Place;
use super::{
    Defaults, Fired, GONE, INVALID, LIMIT, ListSpec, Mode, OFF, OwnerSpec, PageSpec, Part, Refused,
    UNSUPPORTED, old_look, parts, pictures, stories,
};

/// An app as a resource describes it: pictures by the names that resource gave them, an icon by
/// a stock app's word or a picture's name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct AppSpec {
    pub label: String,
    pub icon: Option<String>,
    pub badge: bool,
    pub rows: Option<Rows>,
    pub gallery: Option<Vec<Album>>,
    /// Lower stands before the resources' other apps.
    pub order: i32,
    /// The number beside its name, 0 for none.
    pub number: u32,
    /// Its own page, or its own list (`showing`): in place of a borrowed screen.
    pub page: Option<PageSpec>,
    pub list: Option<ListSpec>,
}

/// One app of a resource on one player's phone.
#[derive(Clone, Debug)]
pub(super) struct Owned {
    pub(super) id: u32,
    pub(super) resource: String,
    pub(super) spec: AppSpec,
}

/// One player's phone.
#[derive(Debug, Default)]
pub(super) struct Phone {
    pub(super) apps: Vec<Owned>,
    /// Per stock app: the mode a resource set (and which), its dot, greyed out.
    pub(super) modes: BTreeMap<String, (String, Mode)>,
    pub(super) badges: BTreeMap<String, String>,
    pub(super) disabled: BTreeMap<String, String>,
    /// The parts the server fills, the resource that filled each last, and their apps' ids.
    pub(super) contacts: parts::Contacts,
    pub(super) messages: stories::Messages,
    pub(super) news: stories::News,
    pub(super) gallery: stories::Gallery,
    pub(super) fillers: BTreeMap<Part, String>,
    pub(super) part_ids: BTreeMap<Part, u32>,
    pub(super) pictures: pictures::Pictures,
    /// What the game said it can do; until it says, it can.
    pub(super) support: Option<Support>,
    pub(super) state: Option<i32>,
    pub(super) open: Option<Target>,
    /// What the game was sent last.
    pub(super) sent: Option<Setup>,
    pub(super) reports: VecDeque<Instant>,
    /// The phone a resource keeps for the player, and whether this game heard everyone's since
    /// it connected (`models`).
    pub(super) model: Option<super::models::Kept>,
    pub(super) models_sent: bool,
    /// The entries resources put in apps, the numbers of the lists that stand in for stock apps
    /// and the titles resources gave them, and where the player is in the open one.
    pub(super) entries: Vec<Entry>,
    pub(super) stock_tiles: BTreeMap<String, u32>,
    pub(super) stock_titles: BTreeMap<String, (String, String)>,
    pub(super) place: Option<Place>,
    pub(super) serial: u32,
    /// What the game was told of the apps with a page or a list of their own (`showing`).
    pub(super) told: Told,
    /// The player's name, and whose phone a resource says it is.
    pub(super) name: String,
    pub(super) owner: Option<(String, OwnerSpec)>,
}

/// Every player's phone, what the games are to be sent and what resources are to hear.
#[derive(Debug, Default)]
pub(crate) struct Registry {
    pub(super) phones: BTreeMap<u64, Phone>,
    pub(super) next_id: u32,
    pub(super) out: Vec<(u64, Order)>,
    pub(super) packets: Vec<(u64, ToClient)>,
    pub(super) fired: Vec<Fired>,
    /// The pictures of the running resources' pages, by their paths: the page's files are not
    /// among those a script reads, and an icon may be one of them.
    page_pictures: BTreeMap<String, PagePictures>,
}

/// The pictures of a resource's pages, by their paths.
pub(crate) type PagePictures = BTreeMap<String, Arc<Vec<u8>>>;

impl Registry {
    /// Resource `name` starts, with `pictures` among its pages' files.
    pub(crate) fn set_page_pictures(&mut self, name: &str, pictures: PagePictures) {
        self.page_pictures.insert(name.to_owned(), pictures);
    }

    /// The picture at `path` among the files of resource `name`'s pages.
    pub(crate) fn page_picture(&self, name: &str, path: &str) -> Option<Arc<Vec<u8>>> {
        self.page_pictures.get(name)?.get(path).cloned()
    }

    /// Player `id` came: their phone is empty, and `name`'s until a resource says whose it is.
    pub(crate) fn joined(&mut self, id: u64, name: &str) {
        name.clone_into(&mut self.phones.entry(id).or_default().name);
        self.name_empty(id);
    }

    /// Player `id` left: their phone is forgotten.
    pub(crate) fn left(&mut self, id: u64) {
        let gone = self.phones.remove(&id);
        self.out.retain(|(player, _)| *player != id);
        self.packets.retain(|(player, _)| *player != id);
        self.model_left(id, gone);
    }

    /// Player `id`'s game reconnected: it is sent everything again, and says again what it can.
    pub(crate) fn reconnected(&mut self, id: u64) {
        if let Some(phone) = self.phones.get_mut(&id) {
            phone.sent = None;
            phone.pictures.unsent();
            phone.support = None;
            phone.state = None;
            phone.open = None;
            phone.reports.clear();
            phone.models_sent = false;
            phone.told = Told::default();
            phone.place = None;
        }
        self.out.retain(|(player, _)| *player != id);
        self.packets.retain(|(player, _)| *player != id);
    }

    /// Resource `name` stopped: its apps, what it set of stock apps, the parts it filled and its
    /// pictures go.
    pub(crate) fn stopped(&mut self, name: &str) {
        self.page_pictures.remove(name);
        for phone in self.phones.values_mut() {
            phone.apps.retain(|app| app.resource != name);
            phone.modes.retain(|_, (resource, _)| resource != name);
            phone.badges.retain(|_, resource| resource != name);
            phone.disabled.retain(|_, resource| resource != name);
            let filled: Vec<Part> = phone
                .fillers
                .iter()
                .filter(|(_, resource)| *resource == name)
                .map(|(part, _)| *part)
                .collect();
            for part in filled {
                phone.clear(part);
            }
            phone.entries.retain(|entry| entry.resource != name);
            phone
                .stock_titles
                .retain(|_, (resource, _)| resource != name);
            phone.owner.take_if(|(resource, _)| resource == name);
            phone.pictures.stopped(name);
        }
        self.models_stopped(name);
    }

    pub(super) fn phone(&mut self, player: u64) -> Result<&mut Phone, Refused> {
        self.phones.get_mut(&player).ok_or(GONE)
    }

    /// Whether resources can put apps in player `player`'s phone (`on`: the `phone` game system
    /// for them).
    pub(crate) fn supported(&self, on: bool, player: u64) -> Result<(), Refused> {
        let phone = self.phones.get(&player).ok_or(GONE)?;
        if !on {
            return Err(OFF);
        }
        match phone.support {
            Some(support) if !support.apps => Err(UNSUPPORTED),
            _ => Ok(()),
        }
    }

    /// A new app of `resource` on `player`'s phone: its id.
    pub(crate) fn add_app(
        &mut self,
        on: bool,
        player: u64,
        resource: &str,
        spec: AppSpec,
    ) -> Result<u32, Refused> {
        self.supported(on, player)?;
        let id = self.fresh_id();
        let phone = self.phone(player)?;
        if phone.places_taken() >= MAX_APPS {
            return Err(LIMIT);
        }
        check(id, &spec)?;
        phone.apps.push(Owned {
            id,
            resource: resource.to_owned(),
            spec,
        });
        Ok(id)
    }

    /// An id no app has had since the server started (never 0).
    pub(super) fn fresh_id(&mut self) -> u32 {
        self.next_id = self.next_id.checked_add(1).unwrap_or(1);
        self.next_id
    }

    pub(super) fn owned(&mut self, resource: &str, id: u32) -> Option<(u64, &mut Owned)> {
        self.phones.iter_mut().find_map(|(player, phone)| {
            phone
                .apps
                .iter_mut()
                .find(|app| app.id == id && app.resource == resource)
                .map(|app| (*player, app))
        })
    }

    /// `resource`'s app `id` described anew.
    pub(crate) fn set_app(
        &mut self,
        resource: &str,
        id: u32,
        spec: AppSpec,
    ) -> Result<(), Refused> {
        let (_, app) = self.owned(resource, id).ok_or(GONE)?;
        check(id, &spec)?;
        app.spec = spec;
        Ok(())
    }

    /// `resource`'s app `id` taken off its player's phone. False when it was not there.
    pub(crate) fn remove_app(&mut self, resource: &str, id: u32) -> bool {
        let Some((player, _)) = self.owned(resource, id) else {
            return false;
        };
        let Some(phone) = self.phones.get_mut(&player) else {
            return false;
        };
        phone.apps.retain(|app| app.id != id);
        phone.entries.retain(|entry| entry.app != Target::App(id));
        phone.place.take_if(|place| place.tile == id);
        if phone.open == Some(Target::App(id)) {
            phone.open = None;
        }
        true
    }

    /// The player `resource`'s app `id` is on.
    pub(crate) fn player_of(&mut self, resource: &str, id: u32) -> Option<u64> {
        self.owned(resource, id).map(|(player, _)| player)
    }

    /// The ids of `resource`'s apps on `player`'s phone, in the order they were added.
    pub(crate) fn apps_of(&self, player: u64, resource: &str) -> Vec<u32> {
        self.phones.get(&player).map_or_else(Vec::new, |phone| {
            phone
                .apps
                .iter()
                .filter(|app| app.resource == resource)
                .map(|app| app.id)
                .collect()
        })
    }

    /// Picture `name` of `resource` for `player`'s phone, from a PNG.
    pub(crate) fn set_picture(
        &mut self,
        on: bool,
        player: u64,
        resource: &str,
        name: &str,
        png: &[u8],
    ) -> Result<(), Refused> {
        let phone = self.phones.get(&player).ok_or(GONE)?;
        if phone.support.is_some_and(|support| !support.pictures) {
            return Err(UNSUPPORTED);
        }
        if !on {
            return Err(OFF);
        }
        self.phone(player)?.pictures.set(resource, name, png)
    }

    /// How `player` holds their phone, by its word; none before their game said.
    pub(crate) fn state(&self, player: u64) -> Option<&'static str> {
        let phone = self.phones.get(&player)?;
        phone.state.map(phone::state_word)
    }

    /// The setups and pictures that changed, for the games (`defaults`: the server's settings for
    /// the stock apps). A game whose `phone` game system is off shows none of it until it is on;
    /// a game that has not said what its phone can do yet is sent nothing.
    pub(crate) fn flush(&mut self, defaults: &Defaults) {
        self.flush_models();
        for (&player, phone) in &mut self.phones {
            // A game is sent its phone once it said what its phone can do.
            if phone.support.is_none() {
                continue;
            }
            for picture in phone.pictures.take_unsent() {
                self.out.push((player, Order::PhonePicture(picture)));
            }
            phone.leave_gone();
            let packets = phone.untold();
            self.packets
                .extend(packets.into_iter().map(|packet| (player, packet)));
            let setup = phone.setup(defaults);
            if phone.sent.as_ref() == Some(&setup) {
                continue;
            }
            phone.sent = Some(setup.clone());
            match setup.checked() {
                Ok(setup) => self.out.push((player, Order::Phone(setup))),
                Err(_) => warn!(
                    "resource",
                    "player {player}'s phone setup was not sent: it does not hold"
                ),
            }
        }
    }

    /// What the games are to be sent, oldest first.
    pub(crate) fn take_out(&mut self) -> Vec<(u64, Order)> {
        std::mem::take(&mut self.out)
    }

    /// What resources are to hear, oldest first.
    pub(crate) fn take_fired(&mut self) -> Vec<Fired> {
        std::mem::take(&mut self.fired)
    }
}

/// An app as its game is sent it, when it holds.
pub(super) fn check(id: u32, spec: &AppSpec) -> Result<(), Refused> {
    spec.page.as_ref().map_or(Ok(()), PageSpec::checked)?;
    spec.list.as_ref().map_or(Ok(()), ListSpec::checked)?;
    let app = app_of(id, spec, |name| Some(name.to_owned()));
    Setup {
        apps: vec![app],
        ..Setup::default()
    }
    .checked()
    .map(|_| ())
    .map_err(|_| INVALID)
}

/// The app of `spec`, its pictures named by `picture` (none: the picture is not set).
pub(super) fn app_of(id: u32, spec: &AppSpec, picture: impl Fn(&str) -> Option<String>) -> App {
    let icon = spec.icon.as_deref().and_then(|icon| {
        if phone::is_stock(icon) {
            Some(Icon::Stock(icon.to_owned()))
        } else {
            picture(icon).map(Icon::Picture)
        }
    });
    let screen = match (&spec.rows, &spec.gallery) {
        (Some(rows), _) => Screen::Settings(rows.clone()),
        (None, Some(albums)) => Screen::Gallery(
            albums
                .iter()
                .map(|album| Album {
                    title: album.title.clone(),
                    cover: album.cover.as_deref().and_then(&picture),
                    photos: album.photos.iter().filter_map(|p| picture(p)).collect(),
                })
                .collect(),
        ),
        (None, None) => Screen::None,
    };
    App {
        id,
        label: showing::numbered(&spec.label, spec.number),
        icon,
        screen,
        badge: spec.badge || spec.number > 0,
    }
}

impl Phone {
    /// The resources' apps as the game is sent them, by their order. One that shows something of
    /// its own opens nothing of the game's; a game that cannot show it is given a borrowed screen.
    pub(super) fn resource_apps(&self) -> impl Iterator<Item = App> + '_ {
        let mut apps: Vec<&Owned> = self.apps.iter().collect();
        apps.sort_by_key(|owned| owned.spec.order);
        apps.into_iter().map(|owned| {
            let app = app_of(owned.id, &owned.spec, |name| {
                self.pictures.wire_name(&owned.resource, name)
            });
            let screen = match (&owned.spec.page, &owned.spec.list) {
                (Some(_), _) if self.shows_apps() => Screen::None,
                (Some(_), _) => Screen::Settings(old_look::no_page(&owned.spec.label)),
                (None, Some(_)) => self.old_screen(owned.id, &Target::App(owned.id)),
                (None, None) => app.screen,
            };
            App { screen, ..app }
        })
    }
}

/// A picture as its game is sent it.
pub(crate) fn picture(name: String, png: &[u8]) -> Picture {
    use base64::Engine;
    Picture {
        name,
        png: base64::engine::general_purpose::STANDARD.encode(png),
    }
}
