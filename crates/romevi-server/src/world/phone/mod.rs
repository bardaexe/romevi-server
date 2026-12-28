// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own phone for server resources (`player.Phone`, `PhoneApp`; their Lua is
//! `romevi-script`'s `api/phone.lua`, their primitives `resources/api/phone.rs`): what each
//! resource put in each player's phone, what each game was sent, and the checks of what the games
//! report.
//!
//! The server decides; the game shows and reports. A player's phone is one setup
//! ([`romevi_session::phone::Setup`]) put together from every resource's apps, hidden and taken
//! stock apps, sent whole when it changes; a picture goes before the setup that names it. A game
//! reports what the player did in an app by its id and a row; the registry raises a hook only for
//! an app that player has and a row it shows ([`Registry::event`]), within
//! [`phone::REPORTS_PER_SECOND`].
//!
//! The `phone` game system off (for the server or that player) refuses new apps with `'off'`; the
//! game, which is told its game systems, shows none of the setup until it is on again.
//!
//! Here: the settings and the words of refusal; `registry`: each phone and what resources ask
//! of it; `models`: the phone each player takes out; `reports`: what the games report; `stock`:
//! the stock apps; `filling`, `parts`, `stories`: the parts the server fills in place of stock
//! apps; `entries`: what resources add to apps one by one; `views` and `acts`: the lists that show
//! them and what the player does there (`entry_hooks`: what resources hear, `former`: the parts'
//! content in the same list, `old_look`: for a game that cannot show it); `showing`: what each game
//! is told of the apps with a page or a list of their own, and whose phone it is.

mod acts;
mod empty;
mod entries;
mod entry_hooks;
mod filling;
mod former;
mod models;
mod old_look;
mod part_hooks;
mod parts;
pub(crate) mod pictures;
mod registry;
mod reports;
mod showing;
mod stock;
mod stories;
#[cfg(test)]
mod tests;
mod views;

use crate::config::{Place, Setting, Takes, Value, place};
pub(crate) use entries::{ENTRY_APPS, EntrySpec, Line};
pub(crate) use entry_hooks::EntryFired;
pub(crate) use part_hooks::PartFired;
pub(crate) use parts::Contact;
pub(crate) use registry::{AppSpec, Registry};
use registry::{Phone, app_of, picture};
pub(crate) use reports::Fired;
pub(crate) use showing::{ListSpec, OwnerSpec, PageSpec};
pub(crate) use stock::{Defaults, Mode, Part, StockChange};
pub(crate) use stories::{Article, GalleryAlbum, Message, Thread};

/// A stock app's switch: on unless server.toml says otherwise.
const fn switch(name: &'static str, place: Place) -> Setting {
    Setting::live(
        name,
        place,
        Takes::Switch,
        Value::Switch(true),
        module_path!(),
    )
}

/// The switch of a stock app of [`stock::APP_SWITCHES`].
const fn app_switch((name, app): (&'static str, &'static str)) -> Setting {
    switch(name, place("phone.apps", app))
}

/// The switches of the stock apps for every player (`stock::Defaults::read` reads them).
pub(crate) const SETTINGS: &[Setting] = &[
    switch(stock::CONTACTS_SWITCH, place("phone", "contacts")),
    app_switch(stock::APP_SWITCHES[0]),
    app_switch(stock::APP_SWITCHES[1]),
    app_switch(stock::APP_SWITCHES[2]),
    app_switch(stock::APP_SWITCHES[3]),
    app_switch(stock::APP_SWITCHES[4]),
    app_switch(stock::APP_SWITCHES[5]),
    app_switch(stock::APP_SWITCHES[6]),
    app_switch(stock::APP_SWITCHES[7]),
    app_switch(stock::APP_SWITCHES[8]),
    app_switch(stock::APP_SWITCHES[9]),
    app_switch(stock::APP_SWITCHES[10]),
    app_switch(stock::APP_SWITCHES[11]),
    app_switch(stock::APP_SWITCHES[12]),
];

/// Why a resource's call was not carried out: the word its script gets.
pub(crate) type Refused = &'static str;
pub(crate) const GONE: Refused = "gone";
pub(crate) const OFF: Refused = "off";
pub(crate) const UNSUPPORTED: Refused = "unsupported";
pub(crate) const LIMIT: Refused = "limit";
pub(crate) const INVALID: Refused = "invalid";
pub(crate) const NOT_PNG: Refused = "not-png";
pub(crate) const TOO_LARGE: Refused = "too-large";
