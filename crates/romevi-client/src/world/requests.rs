// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the shared world of this game has for the server: what it asks and what it simulates.

use romevi_session::{entity::Report, packet::ToServer};

use super::{
    events, look, model_screens, models, money, objects, peds, phone, sitting, streets, vehicles,
};

/// What this game asks the server for: seats and vehicles, the peds' tasks that ended here,
/// pickups, the map's objects broken or looted here, street population, what the player did with
/// the game's UI for resources (`crate::gameui`), with the phone ([`phone`]), the answers to look orders, the player's sit
/// ([`sitting`]), the game's own money's changes ([`money`]), what the server asked of models
/// ([`models`]), the screens the player uses ([`model_screens`]), the street event this game hosts
/// ([`events`]) and where the loading screen and the camera over the sky are
/// ([`crate::platform::sky`]).
pub(crate) fn requests() -> Vec<ToServer> {
    let mut asked = vehicles::requests();
    asked.extend(peds::requests());
    asked.extend(objects::requests());
    asked.extend(streets::requests());
    asked.extend(crate::gameui::requests());
    asked.extend(phone::requests());
    asked.extend(look::requests());
    asked.extend(sitting::requests());
    asked.extend(money::requests());
    asked.extend(models::requests());
    asked.extend(model_screens::requests());
    asked.extend(events::requests());
    asked.extend(crate::platform::sky::requests());
    asked
}

/// The state of the shared vehicles, peds and objects this game simulates, for a sync.
pub(crate) fn reports() -> Vec<Report> {
    [vehicles::reports(), peds::reports(), objects::reports()].concat()
}
