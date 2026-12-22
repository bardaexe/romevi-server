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
//! apps.

mod filling;
mod models;
mod part_hooks;
mod parts;
mod pictures;
mod registry;
mod reports;
mod stock;
mod stories;
#[cfg(test)]
mod tests;

pub(crate) use part_hooks::PartFired;
pub(crate) use parts::Contact;
pub(crate) use registry::{AppSpec, Registry};
use registry::{Phone, app_of, picture};
pub(crate) use reports::Fired;
pub(crate) use stock::{Defaults, Mode, Part, StockChange};
pub(crate) use stories::{Article, GalleryAlbum, Message, Thread};

/// A stock app's switch: on unless server.cfg says otherwise.
const fn switch(name: &'static str) -> crate::config::Setting {
    crate::config::Setting::live(
        name,
        crate::config::Takes::Switch,
        crate::config::Value::Switch(true),
        module_path!(),
    )
}

/// The switches of the stock apps for every player (`stock::Defaults::read` reads them).
pub(crate) const SETTINGS: &[crate::config::Setting] = &[
    switch(stock::CONTACTS_SWITCH),
    switch(stock::APP_SWITCHES[0].0),
    switch(stock::APP_SWITCHES[1].0),
    switch(stock::APP_SWITCHES[2].0),
    switch(stock::APP_SWITCHES[3].0),
    switch(stock::APP_SWITCHES[4].0),
    switch(stock::APP_SWITCHES[5].0),
    switch(stock::APP_SWITCHES[6].0),
    switch(stock::APP_SWITCHES[7].0),
    switch(stock::APP_SWITCHES[8].0),
    switch(stock::APP_SWITCHES[9].0),
    switch(stock::APP_SWITCHES[10].0),
    switch(stock::APP_SWITCHES[11].0),
    switch(stock::APP_SWITCHES[12].0),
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
