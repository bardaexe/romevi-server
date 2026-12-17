// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in this game, as the server's owner set it: the map (fog, the game's own idle
//! entry), each place type, the game's activities and its street events, and whether players'
//! body poses and their clips are shared ([`crate::body_pose`]). It arrives as the order
//! `features` ([`crate::Order::Features`], schema 1) with the world's: when the push stream
//! opens, every minute and when a setting changes.
//!
//! Only a server of the same protocol sends it, so every field is there and of its type. Place
//! types this game does not know are kept and ignored; a place type the server does not name is
//! off.
use crate::Error;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
    pub places: BTreeMap<String, bool>,
    /// The game's activities (gym, golf, races, ...).
    pub activities: bool,
    /// The game's random street events.
    pub world_events: bool,
    /// Players' body poses are shared: this game sends its player's and shows the others'.
    pub body_poses: bool,
    /// With them, the clips each player's body plays.
    pub body_pose_clips: bool,
}

impl Features {
    /// Read the order's fields: every one must be there with its type, and the schema must be
    /// [`SCHEMA`]. Place types this game does not know are kept.
    pub fn parse(value: &serde_json::Value) -> Result<Self, Error> {
        Self::deserialize(value)
            .map_err(|_| Error::BadFrame)?
            .checked()
    }

    /// The features, when they are ones a game takes: as [`Features::parse`] checks them.
    pub fn checked(self) -> Result<Self, Error> {
        let features = self;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn good() -> serde_json::Value {
        json!({
            "schema": 1, "revision": 7, "mapRevealed": true, "mapIdleEntry": false,
            "places": {"gun_shops": true, "banks": false},
            "activities": false, "worldEvents": true,
            "bodyPoses": true, "bodyPoseClips": false
        })
    }

    #[test]
    fn reads_the_server_s_features() {
        let features = Features::parse(&good()).unwrap();
        assert_eq!(features.revision, 7);
        assert!(features.map_revealed && !features.map_idle_entry);
        assert!(!features.activities && features.world_events);
        assert!(features.body_poses && !features.body_pose_clips);
        assert!(features.place("gun_shops"));
        assert!(!features.place("banks"));
        // Not named: off.
        assert!(!features.place("clubs"));
    }

    #[test]
    fn unknown_places_are_kept_and_every_field_is_needed() {
        let mut more = good();
        more["places"]["space_stations"] = json!(true);
        let features = Features::parse(&more).unwrap();
        assert!(features.place("gun_shops"));
        // Kept, but nothing in this game asks for it.
        assert!(features.place("space_stations"));
        // Without places, activities or world events: not this protocol's features.
        let bare = json!({"schema": 1, "revision": 1, "mapRevealed": false, "mapIdleEntry": true});
        assert!(Features::parse(&bare).is_err());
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
            ("bodyPoses", json!("on")),
            ("bodyPoseClips", json!(null)),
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
}
