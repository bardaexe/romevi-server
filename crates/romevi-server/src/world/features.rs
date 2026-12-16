// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in every player's game: the map (`map_revealed`, `map_idle_entry`), each place
//! type (shops, banks, clubs, ...), the game's activities and its street events. The owner sets
//! each with a switch in server.cfg or on the console (`set gun_shops off`); the server tells
//! every game in the event `romevi:features` (schema 1), sent with `romevi:world`: when the push
//! stream opens, every minute and when a setting changes.
//!
//! The place types travel as a map from the setting's name to its switch, so a new place type
//! changes no schema: a game ignores a name it does not know and takes a name that is missing as
//! off.

use crate::config::{Setting, Takes, Value};
use romevi_session::{Error, resource::Event};
use std::collections::BTreeMap;

/// The event's name.
pub(crate) const EVENT: &str = "romevi:features";
/// The event's schema.
pub(crate) const SCHEMA: u32 = 1;

/// The place types, each its own switch, with its default. Each is in [`SETTINGS`] too.
pub(crate) const PLACES: [(&str, bool); 20] = [
    ("gun_shops", true),
    ("clothing_shops", true),
    ("barbers", true),
    ("tattoo_shops", true),
    ("pawn_shops", true),
    ("jewelry_stores", true),
    ("convenience_stores", true),
    ("liquor_stores", true),
    ("restaurants", true),
    ("bars", true),
    ("mod_shops", true),
    ("pay_and_spray", true),
    ("car_washes", true),
    ("gas_stations", true),
    ("clubs", true),
    ("banks", true),
    ("atms", true),
    ("safehouses", true),
    ("garages", true),
    ("real_estate", false),
];

/// The other switches of this module and their defaults.
pub(crate) const MAP_REVEALED: (&str, bool) = ("map_revealed", true);
pub(crate) const MAP_IDLE_ENTRY: (&str, bool) = ("map_idle_entry", false);
pub(crate) const ACTIVITIES: (&str, bool) = ("activities", false);
pub(crate) const WORLD_EVENTS: (&str, bool) = ("world_events", false);

/// The switches besides the place types': the map revealed, the map's idle entry, the
/// activities and the street events.
const OTHER_SWITCHES: usize = 4;

/// The switches of the map, of each place type, of the activities and of the street events, as
/// settings.
pub(crate) const SETTINGS: [Setting; PLACES.len() + OTHER_SWITCHES] = {
    let mut list = [switch(MAP_REVEALED); PLACES.len() + OTHER_SWITCHES];
    list[1] = switch(MAP_IDLE_ENTRY);
    let mut place = 0;
    while place < PLACES.len() {
        list[2 + place] = switch(PLACES[place]);
        place += 1;
    }
    list[2 + PLACES.len()] = switch(ACTIVITIES);
    list[3 + PLACES.len()] = switch(WORLD_EVENTS);
    list
};

/// One switch of this module as a setting.
const fn switch((name, default): (&'static str, bool)) -> Setting {
    Setting::live(name, Takes::Switch, Value::Switch(default), module_path!())
}

/// The owner's switches as the server reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Features {
    pub map_revealed: bool,
    pub map_idle_entry: bool,
    /// One per [`PLACES`], in its order.
    pub places: [bool; PLACES.len()],
    pub activities: bool,
    pub world_events: bool,
}

impl Default for Features {
    fn default() -> Self {
        Self::from_convars(&BTreeMap::new())
    }
}

impl Features {
    /// From the convars; a switch not set, or set to something that is not a switch, is its
    /// default.
    pub(crate) fn from_convars(convars: &BTreeMap<String, String>) -> Self {
        let switch = |(name, default): (&str, bool)| {
            convars
                .get(name)
                .and_then(|value| crate::config::switch(value))
                .unwrap_or(default)
        };
        Self {
            map_revealed: switch(MAP_REVEALED),
            map_idle_entry: switch(MAP_IDLE_ENTRY),
            places: PLACES.map(switch),
            activities: switch(ACTIVITIES),
            world_events: switch(WORLD_EVENTS),
        }
    }

    /// Whether place type `name` is on; `None` when it is not one.
    #[cfg(test)]
    pub(crate) fn place(&self, name: &str) -> Option<bool> {
        PLACES
            .iter()
            .position(|(known, _)| *known == name)
            .map(|at| self.places[at])
    }

    /// The event every game is sent, with `revision` (the server's clock, as `romevi:world`'s).
    pub(crate) fn event(&self, revision: u64) -> Result<Event, Error> {
        let places: serde_json::Map<String, serde_json::Value> = PLACES
            .iter()
            .zip(self.places)
            .map(|((name, _), on)| ((*name).to_owned(), on.into()))
            .collect();
        Event::new(
            EVENT,
            vec![serde_json::json!({
                "schema": SCHEMA,
                "revision": revision,
                "mapRevealed": self.map_revealed,
                "mapIdleEntry": self.map_idle_entry,
                "places": places,
                "activities": self.activities,
                "worldEvents": self.world_events,
            })],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::features::Features as Received;

    fn convars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn defaults_are_the_owner_s_table() {
        let features = Features::default();
        assert!(features.map_revealed);
        assert!(!features.map_idle_entry);
        assert!(!features.activities);
        assert!(!features.world_events);
        for (name, default) in PLACES {
            assert_eq!(features.place(name), Some(default), "{name}");
        }
        assert_eq!(features.place("real_estate"), Some(false));
        assert_eq!(features.place("shops"), None);
    }

    #[test]
    fn each_switch_is_read_on_its_own() {
        let names = [
            MAP_REVEALED.0,
            MAP_IDLE_ENTRY.0,
            ACTIVITIES.0,
            WORLD_EVENTS.0,
        ]
        .into_iter()
        .chain(PLACES.map(|(name, _)| name));
        let base = Features::default();
        for name in names {
            let default = crate::world::default_of(name).unwrap() == "on";
            let flipped =
                Features::from_convars(&convars(&[(name, if default { "off" } else { "on" })]));
            let differences = [
                flipped.map_revealed != base.map_revealed,
                flipped.map_idle_entry != base.map_idle_entry,
                flipped.activities != base.activities,
                flipped.world_events != base.world_events,
            ]
            .into_iter()
            .chain(flipped.places.iter().zip(base.places).map(|(a, b)| *a != b))
            .filter(|differs| *differs)
            .count();
            assert_eq!(differences, 1, "{name}");
        }
        // Other spellings, and something that is not a switch (the default).
        let odd = Features::from_convars(&convars(&[
            ("map_revealed", "0"),
            ("map_idle_entry", "yes"),
            ("banks", "maybe"),
        ]));
        assert!(!odd.map_revealed && odd.map_idle_entry);
        assert_eq!(odd.place("banks"), Some(true));
    }

    #[test]
    fn the_event_is_what_the_game_reads() {
        let features = Features::from_convars(&convars(&[
            ("map_revealed", "off"),
            ("gun_shops", "off"),
            ("activities", "on"),
        ]));
        let event = features.event(42).unwrap();
        assert_eq!(event.name, EVENT);
        let received = Received::parse(&event.args[0]).unwrap();
        assert_eq!(received.revision, 42);
        assert!(!received.map_revealed && !received.map_idle_entry);
        assert!(received.activities && !received.world_events);
        assert!(!received.place("gun_shops"));
        assert!(received.place("banks"));
        assert!(!received.place("real_estate"));
        assert_eq!(received.places.len(), PLACES.len());
        // It goes the way every event goes.
        let token = event.token().unwrap();
        assert_eq!(Event::parse(&token).unwrap(), event);
    }

    #[test]
    fn every_setting_is_a_world_setting_with_a_default() {
        for name in [
            MAP_REVEALED.0,
            MAP_IDLE_ENTRY.0,
            ACTIVITIES.0,
            WORLD_EVENTS.0,
        ]
        .into_iter()
        .chain(PLACES.map(|(name, _)| name))
        {
            let setting = crate::world::setting(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(setting.takes, Takes::Switch, "{name}");
            assert!(setting.default.shown().is_some(), "{name}");
        }
        let check = |name: &str, value: &str| crate::world::setting(name).unwrap().check(value);
        assert!(check("gun_shops", "sometimes").is_err());
        assert!(check("atms", "off").is_ok());
    }
}
