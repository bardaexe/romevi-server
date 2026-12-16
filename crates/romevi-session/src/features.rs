// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in this game, as the server's owner set it: the map (fog, the game's own idle
//! entry), each place type, the game's activities and its street events. It arrives as the event
//! `romevi:features` (schema 1) with `romevi:world`: when the push stream opens, every minute and
//! when a setting changes.
//!
//! Read tolerantly, so a later server can add to it without a new schema: fields this game does
//! not know are ignored, and so are place types it does not know; a place type the server does
//! not name is off. The types of the fields it knows are strict.
use crate::{Error, resource::Event};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The event's name.
pub const EVENT: &str = "romevi:features";
/// The schema this game reads.
pub const SCHEMA: u32 = 1;
/// The most place types one message names, and the longest name.
const MAX_PLACES: usize = 256;
const MAX_NAME: usize = 64;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    pub schema: u32,
    pub revision: u64,
    /// No fog on the radar and the map, every location discovered.
    pub map_revealed: bool,
    /// The game's own "Explore Leonida" entry is left on the map.
    pub map_idle_entry: bool,
    /// Each place type by its setting's name (`gun_shops`, `banks`, ...): on or off.
    #[serde(default)]
    pub places: BTreeMap<String, bool>,
    /// The game's activities (gym, golf, races, ...).
    #[serde(default)]
    pub activities: bool,
    /// The game's random street events.
    #[serde(default)]
    pub world_events: bool,
}

impl Features {
    /// Read the event's argument. Fields and place types this game does not know are ignored;
    /// the ones it knows must have their types, and the schema must be [`SCHEMA`].
    pub fn parse(value: &serde_json::Value) -> Result<Self, Error> {
        let features = Self::deserialize(value).map_err(|_| Error::BadFrame)?;
        let named = |name: &String| (1..=MAX_NAME).contains(&name.len());
        if features.schema != SCHEMA
            || features.places.len() > MAX_PLACES
            || !features.places.keys().all(named)
        {
            return Err(Error::BadFrame);
        }
        Ok(features)
    }

    /// Whether place type `name` is on: off when the server did not name it.
    pub fn place(&self, name: &str) -> bool {
        self.places.get(name).copied().unwrap_or(false)
    }

    /// The same settings, whatever their revision.
    pub fn same_settings(&self, other: &Self) -> bool {
        Self {
            revision: 0,
            ..self.clone()
        } == Self {
            revision: 0,
            ..other.clone()
        }
    }
}

static FEATURES: Mutex<Option<Features>> = Mutex::new(None);

/// The features held. A thread that panicked while holding them left a whole value (updates
/// only replace it), so a poisoned lock is taken as it is.
fn held() -> MutexGuard<'static, Option<Features>> {
    FEATURES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The session ended: the next server says again.
pub fn clear() {
    *held() = None;
}

/// What the server last said; none before it said anything (an older server never does).
pub fn current() -> Option<Features> {
    held().clone()
}

/// Take the server's `romevi:features` of one synchronisation; an older revision than the one
/// held is dropped.
pub fn receive(events: &[Event]) -> Result<(), Error> {
    for event in events.iter().filter(|event| event.name == EVENT) {
        let features = Features::parse(event.args.first().ok_or(Error::BadFrame)?)?;
        let mut held = held();
        if held
            .as_ref()
            .is_none_or(|old| features.revision >= old.revision)
        {
            *held = Some(features);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn good() -> serde_json::Value {
        json!({
            "schema": 1, "revision": 7, "mapRevealed": true, "mapIdleEntry": false,
            "places": {"gun_shops": true, "banks": false},
            "activities": false, "worldEvents": true
        })
    }

    #[test]
    fn reads_the_server_s_features() {
        let features = Features::parse(&good()).unwrap();
        assert_eq!(features.revision, 7);
        assert!(features.map_revealed && !features.map_idle_entry);
        assert!(!features.activities && features.world_events);
        assert!(features.place("gun_shops"));
        assert!(!features.place("banks"));
        // Not named: off.
        assert!(!features.place("clubs"));
    }

    #[test]
    fn unknown_fields_and_places_are_ignored() {
        let mut later = good();
        later["weatherMachine"] = json!({"on": true});
        later["places"]["space_stations"] = json!(true);
        let features = Features::parse(&later).unwrap();
        assert!(features.place("gun_shops"));
        // Kept, but nothing in this game asks for it.
        assert!(features.place("space_stations"));
        // Without places, activities or world events: all off.
        let bare = json!({"schema": 1, "revision": 1, "mapRevealed": false, "mapIdleEntry": true});
        let features = Features::parse(&bare).unwrap();
        assert!(features.places.is_empty() && !features.activities && !features.world_events);
    }

    #[test]
    fn wrong_types_and_schemas_are_refused() {
        for (field, value) in [
            ("schema", json!(2)),
            ("schema", json!("1")),
            ("revision", json!(-1)),
            ("mapRevealed", json!("on")),
            ("mapIdleEntry", json!(1)),
            ("places", json!(["gun_shops"])),
            ("activities", json!(null)),
        ] {
            let mut bad = good();
            bad[field] = value;
            assert!(Features::parse(&bad).is_err(), "{field}");
        }
        let mut bad = good();
        bad["places"]["gun_shops"] = json!("yes");
        assert!(Features::parse(&bad).is_err());
        let mut bad = good();
        bad.as_object_mut().unwrap().remove("mapRevealed");
        assert!(Features::parse(&bad).is_err());
        let mut long = good();
        long["places"]["x".repeat(65)] = json!(true);
        assert!(Features::parse(&long).is_err());
        assert!(Features::parse(&json!("features")).is_err());
    }

    #[test]
    fn the_newest_revision_is_kept_and_a_change_is_seen() {
        clear();
        let event = |revision: u64, revealed: bool| {
            let mut value = good();
            value["revision"] = json!(revision);
            value["mapRevealed"] = json!(revealed);
            Event::new(EVENT, vec![value]).unwrap()
        };
        receive(&[event(10, true)]).unwrap();
        receive(&[event(9, false)]).unwrap();
        assert!(current().unwrap().map_revealed);
        receive(&[event(11, false)]).unwrap();
        let now = current().unwrap();
        assert!(!now.map_revealed);
        assert!(!now.same_settings(&Features::parse(&good()).unwrap()));
        let mut later = now.clone();
        later.revision = 99;
        assert!(now.same_settings(&later));
        // Other events are not looked at.
        receive(&[Event::new("romevi:world", vec![json!(1)]).unwrap()]).unwrap();
        clear();
        assert!(current().is_none());
    }
}
