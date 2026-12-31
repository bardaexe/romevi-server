// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in this game, as the server's owner set it: the map's fog, each place type, the
//! game's activities and street events, each game system (the phone, the wheels, the law, ...),
//! and whether the server hands voice on ([`crate::datagram::voice`]). What no server changes is
//! not here: the game's own "Explore Leonida" map entry is always removed, players' body poses
//! and their clips are always shared ([`crate::body_pose`]), and the story's character wheel is
//! always disabled. It arrives as the order `features`
//! ([`crate::Order::Features`], schema 2) with the world's: when the push stream opens, every
//! minute and when a setting changes. A resource may change a place type or a game system for
//! one player: the server lays that over the owner's settings in what that player is sent.
//!
//! Only a server of the same protocol sends it, so every field is there and of its type. Place
//! types and game systems this game does not know are kept and ignored; a place type the server
//! does not name is off, a game system the server does not name keeps its default ([`SYSTEMS`]).

pub mod aim;

use crate::Error;
use crate::datagram::{CLOSEST_SPACING, SPACING};
use aim::{AIM_ASSIST, AimAssist, AimHelp};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

/// The schema this game reads.
pub const SCHEMA: u32 = 2;
/// The most names one map of a message holds (the place types, the game systems).
const MAX_NAMES: usize = 256;
/// The longest name of a place type or a game system.
const MAX_NAME: usize = 64;

/// Every game system by its setting's name, with its default: what a game takes for a system
/// the server does not name, and the server's list of settings (`stamina` has none: only a
/// server's resources change it). A new system is a new entry here, not a change of the wire. The five `..._loot` systems after `world_loot` follow it on the
/// server while nothing sets them; a game is told each as it is to be.
pub const SYSTEMS: [(&str, bool); 73] = [
    ("phone", true),
    ("phone_camera", true),
    ("weapon_wheel", true),
    ("emote_wheel", true),
    ("stunt_jumps", true),
    ("collectibles", true),
    ("photo_ops", true),
    ("police_incidents", true),
    ("police", false),
    ("robberies", false),
    ("world_events_crimes", true),
    ("world_events_encounters", true),
    ("world_events_police", true),
    ("world_events_ambient", true),
    ("money_hud", true),
    ("health_hud", true),
    ("vehicle_name_hud", true),
    ("stamina", true),
    ("rentals", true),
    ("trunk_loot", true),
    ("body_loot", true),
    ("weapon_drops", true),
    ("world_loot", true),
    ("gun_shop_loot", true),
    ("jewelry_store_loot", true),
    ("shop_loot", true),
    ("register_loot", true),
    ("safe_loot", true),
    ("personal_vehicles", true),
    ("vehicle_call_prompt", true),
    ("trunk_prompt", true),
    ("rob_prompt", true),
    ("loot_prompt", true),
    ("pickup_prompt", true),
    ("seat_rest_prompt", true),
    ("order_food_prompt", true),
    ("tip_prompt", true),
    ("lift_prompt", true),
    ("hold_hands_prompt", true),
    ("restrain_prompt", true),
    ("talk_prompt", true),
    ("hail_prompt", true),
    ("pick_lock_prompt", true),
    ("clone_key_prompt", true),
    ("revive_prompt", true),
    ("surrender_prompt", true),
    ("hand_over_weapon_prompt", true),
    ("photo_studio_prompt", true),
    ("security_system_prompt", true),
    ("wasted_screen", true),
    ("combat_roll", false),
    (AIM_ASSIST, false),
    ("unlock_weapons", true),
    ("unlock_weapon_attachments", true),
    ("unlock_weapon_skins", true),
    ("unlock_vehicle_parts", true),
    ("unlock_vehicle_liveries", true),
    ("unlock_vehicle_wheels", true),
    ("unlock_vehicle_paints", true),
    ("unlock_clothing", true),
    ("unlock_hair", true),
    ("unlock_makeup", true),
    ("unlock_tattoos", true),
    ("unlock_radio", true),
    ("reduced_vehicle_damage", false),
    ("vehicle_repair_service", true),
    ("game_hud", true),
    ("minimap", true),
    ("death_system", true),
    ("death_filter", true),
    ("minimap_auto_hide", true),
    ("talking_faces", true),
    ("arrest_release", true),
];

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    pub schema: u32,
    pub revision: u64,
    /// No fog on the radar and the map, every location discovered.
    pub map_revealed: bool,
    /// Each place type by its setting's name (`gun_shops`, `banks`, ...): on or off.
    pub places: BTreeMap<String, bool>,
    /// The game's activities (gym, golf, races, ...).
    pub activities: bool,
    /// The game's random street events.
    pub world_events: bool,
    /// Each game system by its setting's name (`phone`, `weapon_wheel`, ...): on or off.
    pub systems: BTreeMap<String, bool>,
    /// How far apart, in milliseconds, the server takes this game's syncs. Absent (a server that
    /// does not know of it): [`crate::datagram::SPACING`]. A game that does not know of it keeps
    /// to that too, which every server takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_every: Option<u16>,
    /// The preset and the strength of the game's aim help, for a player whose game system
    /// `aim_assist` is on. Absent (a server that does not know of it): the help is the player's own
    /// ([`Features::aim_help`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aim_assist: Option<AimAssist>,
    /// The server hands voice on: a game may open the player's microphone. Absent: it does not.
    #[serde(default)]
    pub voice: bool,
}

impl Features {
    /// Read the order's fields: every one must be there with its type, and the schema must be
    /// [`SCHEMA`]. Place types and game systems this game does not know are kept.
    pub fn parse(value: &serde_json::Value) -> Result<Self, Error> {
        Self::deserialize(value)
            .map_err(|_| Error::BadFrame)?
            .checked()
    }

    /// The features, when they are ones a game takes: as [`Features::parse`] checks them.
    pub fn checked(self) -> Result<Self, Error> {
        let features = self;
        let named = |name: &String| (1..=MAX_NAME).contains(&name.len());
        let bounded =
            |map: &BTreeMap<String, bool>| map.len() <= MAX_NAMES && map.keys().all(named);
        if features.schema != SCHEMA || !bounded(&features.places) || !bounded(&features.systems) {
            return Err(Error::BadFrame);
        }
        Ok(features)
    }

    /// How far apart this game's syncs go: as the server said, within what a game does.
    pub fn sync_spacing(&self) -> Duration {
        self.sync_every
            .map_or(SPACING, |every| Duration::from_millis(u64::from(every)))
            .clamp(CLOSEST_SPACING, SPACING)
    }

    /// What this game does with its aim help: nothing for a server that says nothing of it.
    pub fn aim_help(&self) -> AimHelp {
        aim::help(self.aim_assist.as_ref(), self.system(AIM_ASSIST))
    }

    /// Whether place type `name` is on: off when the server did not name it.
    pub fn place(&self, name: &str) -> bool {
        self.places.get(name).copied().unwrap_or(false)
    }

    /// Whether game system `name` is on: its default ([`SYSTEMS`]) when the server did not name
    /// it, off when this game does not know it either.
    pub fn system(&self, name: &str) -> bool {
        self.systems.get(name).copied().unwrap_or_else(|| {
            SYSTEMS
                .iter()
                .find(|(known, _)| *known == name)
                .is_some_and(|(_, default)| *default)
        })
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
            "schema": 2, "revision": 7, "mapRevealed": true,
            "places": {"gun_shops": true, "banks": false},
            "activities": false, "worldEvents": true,
            "systems": {"phone": false, "weapon_wheel": true}
        })
    }

    #[test]
    fn reads_the_server_s_features() {
        let features = Features::parse(&good()).unwrap();
        assert_eq!(features.revision, 7);
        assert!(features.map_revealed);
        assert!(!features.activities && features.world_events);
        assert!(features.place("gun_shops"));
        assert!(!features.place("banks"));
        // Not named: off.
        assert!(!features.place("clubs"));
        // A server that says nothing of voice has none.
        assert!(!features.voice);
        // One that says nothing of the pace takes a sync every 50 ms; another says how often.
        assert_eq!(features.sync_spacing(), SPACING);
        for (said, taken) in [(25, 25), (1, 16), (500, 50)] {
            let mut paced = good();
            paced["syncEvery"] = json!(said);
            let spacing = Features::parse(&paced).unwrap().sync_spacing();
            assert_eq!(spacing, Duration::from_millis(taken));
        }
        let mut voiced = good();
        voiced["voice"] = json!(true);
        assert!(Features::parse(&voiced).unwrap().voice);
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
        let bare = json!({"schema": 2, "revision": 1, "mapRevealed": false});
        assert!(Features::parse(&bare).is_err());
        let mut no_systems = good();
        no_systems.as_object_mut().unwrap().remove("systems");
        assert!(Features::parse(&no_systems).is_err());
    }

    #[test]
    fn game_systems_are_read_with_their_defaults() {
        let mut more = good();
        more["systems"]["jetpacks"] = json!(true);
        let features = Features::parse(&more).unwrap();
        // Named by the server: its value, whatever the default.
        assert!(!features.system("phone"));
        assert!(features.system("weapon_wheel"));
        // Not named: the default of the list.
        assert!(features.system("emote_wheel"));
        assert!(!features.system("police"));
        // The character wheel is no game system: no server names it, and none can turn it on.
        assert!(SYSTEMS.iter().all(|(name, _)| *name != "character_wheel"));
        assert!(!features.system("character_wheel"));
        // Kept, though nothing in this game asks for it; unknown and not named: off.
        assert!(features.system("jetpacks"));
        assert!(!features.system("hoverboards"));
        // Every default is the list's.
        let bare = Features::parse(&json!({
            "schema": 2, "revision": 1, "mapRevealed": false,
            "places": {}, "activities": false, "worldEvents": false, "systems": {}
        }))
        .unwrap();
        for (name, default) in SYSTEMS {
            assert_eq!(bare.system(name), default, "{name}");
        }
        // Talking faces are on unless the server turns them off.
        assert!(bare.system("talking_faces"));
    }

    #[test]
    fn the_vehicle_name_card_is_shown_unless_the_server_hides_it() {
        let bare = Features::parse(&json!({
            "schema": 2, "revision": 1, "mapRevealed": false,
            "places": {}, "activities": false, "worldEvents": false, "systems": {}
        }))
        .unwrap();
        assert!(bare.system("vehicle_name_hud"));
        let mut hidden = good();
        hidden["systems"]["vehicle_name_hud"] = json!(false);
        assert!(!Features::parse(&hidden).unwrap().system("vehicle_name_hud"));
    }

    #[test]
    fn too_many_or_too_long_system_names_are_refused() {
        let mut long = good();
        long["systems"]["x".repeat(MAX_NAME + 1)] = json!(true);
        assert!(Features::parse(&long).is_err());
        let mut empty = good();
        empty["systems"][""] = json!(true);
        assert!(Features::parse(&empty).is_err());
        let mut many = good();
        for index in 0..=MAX_NAMES {
            many["systems"][format!("system_{index}")] = json!(true);
        }
        assert!(Features::parse(&many).is_err());
        let mut many_places = good();
        for index in 0..=MAX_NAMES {
            many_places["places"][format!("place_{index}")] = json!(true);
        }
        assert!(Features::parse(&many_places).is_err());
    }

    #[test]
    fn wrong_types_and_schemas_are_refused() {
        for (field, value) in [
            ("schema", json!(1)),
            ("schema", json!(3)),
            ("schema", json!("2")),
            ("revision", json!(-1)),
            ("mapRevealed", json!("on")),
            ("places", json!(["gun_shops"])),
            ("activities", json!(null)),
            ("systems", json!(["phone"])),
        ] {
            let mut bad = good();
            bad[field] = value;
            assert!(Features::parse(&bad).is_err(), "{field}");
        }
        let mut bad = good();
        bad["places"]["gun_shops"] = json!("yes");
        assert!(Features::parse(&bad).is_err());
        let mut bad = good();
        bad["systems"]["phone"] = json!(0);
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
