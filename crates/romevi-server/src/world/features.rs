// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in every player's game: the map's fog (`map_revealed`), each place type (shops,
//! banks, clubs, ...), the game's activities and street events, and each game system (the phone,
//! the wheels, the law, ...). The owner sets each with a switch in server.toml or on the console
//! (`set gun_shops off`, `set phone off`); the server tells every game in its order
//! (`Order::Features`, schema 2), sent with the world's: when the push stream opens, every minute
//! and when a setting changes. A resource may turn a place type or a game system on or off for
//! one player ([`Overrides`]); that player's order carries it laid over the owner's switches.
//!
//! What no owner changes has no switch: the game's "Explore Leonida" map entry is always
//! removed, players' body poses and their clips are always shared and the story's character
//! wheel is always disabled.
//!
//! The place types and the game systems travel as maps from the setting's name to its switch, so
//! a new one changes no schema: a game ignores a name it does not know, takes a place type that
//! is missing as off and a game system that is missing as its default.

pub(crate) mod aim;
pub(crate) mod follows;
pub(crate) mod item_rules;
pub(crate) mod rules;

use crate::config::registry::{after_prefix, before_suffix, same_text};
use crate::config::{Place, Setting, Takes, Value, place};
use follows::OnTheirOwn;
use romevi_session::Order;
use romevi_session::gameui::switcher;
use romevi_session::phone::apps;
use std::collections::BTreeMap;

/// The order's schema.
pub(crate) const SCHEMA: u32 = romevi_session::features::SCHEMA;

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
    ("gas_stations", false),
    ("clubs", true),
    ("banks", true),
    ("atms", true),
    ("safehouses", true),
    ("garages", true),
    ("real_estate", false),
];

/// The game systems, each its own switch, with its default: the list the game reads too. Each
/// is in [`SETTINGS`], except [`RESOURCES_ONLY`].
pub(crate) const SYSTEMS: [(&str, bool); romevi_session::features::SYSTEMS.len()] =
    romevi_session::features::SYSTEMS;

/// The game systems without a setting: the game's own unless a resource changes them for a player
/// or a bucket.
const RESOURCES_ONLY: [&str; 1] = ["stamina"];

/// Whether the owner has a setting for game system `name`.
const fn owner_sets(name: &str) -> bool {
    let mut index = 0;
    while index < RESOURCES_ONLY.len() {
        if same_text(RESOURCES_ONLY[index], name) {
            return false;
        }
        index += 1;
    }
    true
}

/// The game system of the game's own money HUD: off while the server keeps no money
/// (`set money_enabled off`), whatever the owner or a resource set.
const MONEY_HUD: &str = "money_hud";

/// The other switches of this module and their defaults.
pub(crate) const MAP_REVEALED: (&str, bool) = ("map_revealed", true);
pub(crate) const ACTIVITIES: (&str, bool) = ("activities", false);
pub(crate) const WORLD_EVENTS: (&str, bool) = ("world_events", false);

/// The switches besides the place types' and the game systems': the map revealed, the
/// activities and the street events.
const OTHER_SWITCHES: usize = 3;

/// How many settings this module has.
const SWITCHES: usize = PLACES.len() + OTHER_SWITCHES + SYSTEMS.len() - RESOURCES_ONLY.len();

/// The switches of the map, of each place type, of the activities, of the street events and of
/// each game system, as settings, in the order the console and the reference show them.
pub(crate) const SETTINGS: [Setting; SWITCHES] = {
    let mut list = [switch(MAP_REVEALED, place(WORLD, MAP_REVEALED.0)); SWITCHES];
    let mut at = 0;
    while at < PLACES.len() {
        list[1 + at] = switch(PLACES[at], place(PLACES_TABLE, PLACES[at].0));
        at += 1;
    }
    list[1 + PLACES.len()] = switch(ACTIVITIES, place(WORLD, ACTIVITIES.0));
    list[2 + PLACES.len()] = switch(WORLD_EVENTS, place(EVENTS_TABLE, "enabled"));
    let (mut system, mut at) = (0, OTHER_SWITCHES + PLACES.len());
    while system < SYSTEMS.len() {
        if owner_sets(SYSTEMS[system].0) {
            list[at] = switch(SYSTEMS[system], system_place(SYSTEMS[system].0));
            at += 1;
        }
        system += 1;
    }
    list
};

/// The tables of server.toml this module's switches are in.
const WORLD: &str = "world";
const PLACES_TABLE: &str = "places";
const EVENTS_TABLE: &str = "world_events";
/// The table of a game system no rule of [`system_place`] puts elsewhere.
const GAME: &str = "game";

/// The game systems whose place in server.toml their name does not say.
const SYSTEM_PLACES: [(&str, Place); 8] = [
    ("phone", place("phone", "enabled")),
    ("phone_camera", place("phone", "camera")),
    ("death_system", place("death", "enabled")),
    ("death_filter", place("death", "filter")),
    ("wasted_screen", place("death", "wasted_screen")),
    ("minimap", place("hud", "minimap")),
    ("minimap_auto_hide", place("hud", "minimap_auto_hide")),
    ("talking_faces", place("voice", "talking_faces")),
];
/// The ends and the beginnings of a game system's name that say its table.
const HUD_SUFFIX: &str = "_hud";
const PROMPT_SUFFIX: &str = "_prompt";
const UNLOCK_PREFIX: &str = "unlock_";
const EVENT_PREFIX: &str = "world_events_";

/// Where server.toml has game system `name`. The list of systems is shared with the game, which
/// knows no files, so the place comes from the name: a new system is in `[game]` by itself.
const fn system_place(name: &'static str) -> Place {
    let mut index = 0;
    while index < SYSTEM_PLACES.len() {
        if same_text(SYSTEM_PLACES[index].0, name) {
            return SYSTEM_PLACES[index].1;
        }
        index += 1;
    }
    if let Some(rest) = before_suffix(name, HUD_SUFFIX) {
        return place("hud", rest);
    }
    if let Some(rest) = before_suffix(name, PROMPT_SUFFIX) {
        return place("prompts", rest);
    }
    if let Some(rest) = after_prefix(name, UNLOCK_PREFIX) {
        return place("unlocks", rest);
    }
    if let Some(rest) = after_prefix(name, EVENT_PREFIX) {
        return place(EVENTS_TABLE, rest);
    }
    place(GAME, name)
}

/// One switch of this module as a setting. One that follows another ([`follows`]) has no default
/// of its own.
const fn switch((name, default): (&'static str, bool), place: Place) -> Setting {
    Setting::live(
        name,
        place,
        Takes::Switch,
        if follows::follows(name) {
            Value::Unset
        } else {
            Value::Switch(default)
        },
        module_path!(),
    )
}

/// The owner's switches as the server reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Features {
    pub map_revealed: bool,
    /// One per [`PLACES`], in its order.
    pub places: [bool; PLACES.len()],
    pub activities: bool,
    pub world_events: bool,
    /// One per [`SYSTEMS`], in its order.
    pub systems: [bool; SYSTEMS.len()],
    /// Which of the systems that follow another something set.
    pub own: OnTheirOwn,
    /// The server hands voice on (`set voice_radius`); not a switch of its own.
    pub voice: bool,
    /// How far apart the games' syncs go, in milliseconds (`set sync_rate`, laid on by the hub).
    pub sync_every: u16,
    /// The preset and the strength of the game's aim help, for whom `aim_assist` is on.
    pub aim: aim::AimAssist,
    /// The server keeps money (`set money_enabled`, laid on by the hub with [`Self::with_money`]):
    /// off, the money HUD is off.
    pub money: bool,
}

impl Default for Features {
    fn default() -> Self {
        Self::from_convars(&BTreeMap::new())
    }
}

/// The place types and game systems a resource set for one player, by setting name: laid over
/// the owner's switches in what that player's game is sent ([`Features::with`]). Only names of
/// [`PLACES`] and [`SYSTEMS`] are kept ([`overridable`]).
pub(crate) type Overrides = BTreeMap<&'static str, bool>;

/// Place type or game system `name` as `convars` set it, its default when they do not; none when
/// it is neither. A game system that follows another is read as its own switch here.
pub(crate) fn switch_in(convars: &BTreeMap<String, String>, name: &str) -> Option<bool> {
    let (_, default) = PLACES
        .iter()
        .chain(SYSTEMS.iter())
        .find(|(known, _)| *known == name)?;
    let set = convars
        .get(name)
        .and_then(|value| crate::config::switch(value));
    Some(set.unwrap_or(*default))
}

/// The setting's own name when `name` is a place type or a game system, the two kinds a
/// resource may set for one player.
pub(crate) fn overridable(name: &str) -> Option<&'static str> {
    PLACES
        .iter()
        .chain(SYSTEMS.iter())
        .find(|(known, _)| *known == name)
        .map(|(known, _)| *known)
}

/// The place type or game system whose name is closest to `name`: what a script that misspelt
/// one most likely meant.
pub(crate) fn closest_overridable(name: &str) -> &'static str {
    PLACES
        .iter()
        .chain(SYSTEMS.iter())
        .map(|(known, _)| *known)
        .min_by_key(|known| edit_distance(name, known))
        .unwrap_or(SYSTEMS[0].0)
}

/// How many single-character insertions, deletions and substitutions turn `from` into `to`.
fn edit_distance(from: &str, to: &str) -> usize {
    let to: Vec<char> = to.chars().collect();
    let mut previous: Vec<usize> = (0..=to.len()).collect();
    for (row, left) in from.chars().enumerate() {
        let mut current = vec![row + 1; to.len() + 1];
        for (column, right) in to.iter().enumerate() {
            let substitution = previous[column] + usize::from(left != *right);
            current[column + 1] = substitution
                .min(previous[column + 1] + 1)
                .min(current[column] + 1);
        }
        previous = current;
    }
    previous[to.len()]
}

impl Features {
    /// From the convars; a switch not set, or set to something that is not a switch, is its
    /// default.
    pub(crate) fn from_convars(convars: &BTreeMap<String, String>) -> Self {
        let own = OnTheirOwn::of(convars);
        let switch = |(name, default): (&str, bool)| {
            convars
                .get(name)
                .filter(|_| owner_sets(name))
                .and_then(|value| crate::config::switch(value))
                .unwrap_or(default)
        };
        Self {
            map_revealed: switch(MAP_REVEALED),
            places: PLACES.map(switch),
            activities: switch(ACTIVITIES),
            world_events: switch(WORLD_EVENTS),
            systems: own.follow(SYSTEMS.map(switch)),
            own,
            voice: false,
            sync_every: romevi_session::datagram::SPACING.as_millis() as u16,
            aim: aim::AimAssist::from_convars(convars),
            money: true,
        }
    }

    /// These switches on a server that keeps money (`kept`) or not: without it the money HUD is
    /// off, whatever the owner set and whatever is laid over it later ([`Self::with`]).
    pub(crate) fn with_money(mut self, kept: bool) -> Self {
        self.money = kept;
        self.money_hud_kept()
    }

    /// Without the server's money there is no money to show: the money HUD is off.
    fn money_hud_kept(mut self) -> Self {
        if !self.money
            && let Some(at) = SYSTEMS.iter().position(|(known, _)| *known == MONEY_HUD)
        {
            self.systems[at] = false;
        }
        self
    }

    /// These switches with one player's `overrides` laid over them.
    pub(crate) fn with(mut self, overrides: &Overrides) -> Self {
        for (name, on) in overrides {
            if let Some(at) = PLACES.iter().position(|(known, _)| known == name) {
                self.places[at] = *on;
            } else if let Some(at) = SYSTEMS.iter().position(|(known, _)| known == name) {
                self.systems[at] = *on;
            }
        }
        self.own = self.own.with(overrides);
        self.systems = self.own.follow(self.systems);
        self.money_hud_kept()
    }

    /// Whether place type or game system `name` is on; `None` when it is neither.
    pub(crate) fn switch(&self, name: &str) -> Option<bool> {
        self.switches()
            .into_iter()
            .find(|(known, _)| *known == name)
            .map(|(_, on)| on)
    }

    /// Every place type and game system with its switch, the place types first, each list in
    /// its order.
    pub(crate) fn switches(&self) -> Vec<(&'static str, bool)> {
        let places = PLACES.iter().zip(self.places);
        let systems = SYSTEMS.iter().zip(self.systems);
        places
            .chain(systems)
            .map(|((name, _), on)| (*name, on))
            .collect()
    }

    /// Whether place type `name` is on; `None` when it is not one.
    #[cfg(test)]
    pub(crate) fn place(&self, name: &str) -> Option<bool> {
        PLACES
            .iter()
            .position(|(known, _)| *known == name)
            .map(|at| self.places[at])
    }

    /// The order a game is sent, with `revision` (the server's clock, as the world's). It also
    /// names the character switcher and the phone's own apps, which are no game systems: how a game
    /// learns this server has them.
    pub(crate) fn order(&self, revision: u64) -> Order {
        let named = |list: &[(&str, bool)], values: &[bool]| -> BTreeMap<String, bool> {
            list.iter()
                .zip(values)
                .map(|((name, _), on)| ((*name).to_owned(), *on))
                .collect()
        };
        Order::Features(romevi_session::features::Features {
            schema: SCHEMA,
            revision,
            map_revealed: self.map_revealed,
            places: named(&PLACES, &self.places),
            activities: self.activities,
            world_events: self.world_events,
            // And that this server has the camera over the sky (`crate::world::sky`), the character
            // switcher, resources' apps on the phone, the sign-in to the console, peds that fall and
            // vehicles that look the same for everyone.
            systems: named(&SYSTEMS, &self.systems)
                .into_iter()
                .chain(
                    [
                        romevi_session::sky::ANNOUNCED,
                        switcher::ANNOUNCED,
                        apps::ANNOUNCED,
                        romevi_session::console::ANNOUNCED,
                        romevi_session::entity::FIGHTS_ANNOUNCED,
                        romevi_session::vehicle_parts::PARTS_ANNOUNCED,
                    ]
                    .map(|name| (name.to_owned(), true)),
                )
                .collect(),
            sync_every: Some(self.sync_every),
            aim_assist: Some(self.aim.sent()),
            voice: self.voice,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let names = [MAP_REVEALED.0, ACTIVITIES.0, WORLD_EVENTS.0]
            .into_iter()
            .chain(PLACES.map(|(name, _)| name))
            .chain(SYSTEMS.map(|(name, _)| name))
            .filter(|name| owner_sets(name));
        let base = Features::default();
        for name in names {
            let default = crate::world::default_of(name).is_none_or(|default| default == "on");
            let flipped =
                Features::from_convars(&convars(&[(name, if default { "off" } else { "on" })]));
            let differences = [
                flipped.map_revealed != base.map_revealed,
                flipped.activities != base.activities,
                flipped.world_events != base.world_events,
            ]
            .into_iter()
            .chain(flipped.places.iter().zip(base.places).map(|(a, b)| *a != b))
            .chain(
                flipped
                    .systems
                    .iter()
                    .zip(base.systems)
                    .map(|(a, b)| *a != b),
            )
            .filter(|differs| *differs)
            .count();
            // What follows it goes along.
            let along = if name == follows::LEADER {
                follows::FOLLOWERS.len()
            } else {
                0
            };
            assert_eq!(differences, 1 + along, "{name}");
        }
        // Other spellings, and something that is not a switch (the default).
        let odd = Features::from_convars(&convars(&[
            ("map_revealed", "0"),
            ("activities", "yes"),
            ("banks", "maybe"),
        ]));
        assert!(!odd.map_revealed && odd.activities);
        assert_eq!(odd.place("banks"), Some(true));
    }

    #[test]
    fn the_order_is_what_the_game_reads() {
        use romevi_session::packet::ToClient;
        let features = Features::from_convars(&convars(&[
            ("map_revealed", "off"),
            ("gun_shops", "off"),
            ("activities", "on"),
        ]));
        // It goes the way every order goes: a packet the game decodes.
        let packet = ToClient::Order(features.order(42)).encode().unwrap();
        let ToClient::Order(romevi_session::Order::Features(received)) =
            ToClient::decode(&packet).unwrap()
        else {
            panic!("the features' order");
        };
        let received = received.checked().unwrap();
        assert_eq!(received.revision, 42);
        assert!(!received.map_revealed);
        assert!(received.activities && !received.world_events);
        assert!(!received.place("gun_shops"));
        assert!(received.place("banks"));
        assert!(!received.place("real_estate"));
        assert_eq!(received.places.len(), PLACES.len());
    }

    #[test]
    fn every_setting_is_a_world_setting_with_a_default() {
        for name in [MAP_REVEALED.0, ACTIVITIES.0, WORLD_EVENTS.0]
            .into_iter()
            .chain(PLACES.map(|(name, _)| name))
            .chain(SYSTEMS.map(|(name, _)| name))
            .filter(|name| owner_sets(name))
        {
            let setting = crate::world::setting(name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(setting.takes, Takes::Switch, "{name}");
            let follows = follows::follows(name);
            assert_eq!(setting.default.shown().is_none(), follows, "{name}");
        }
        let check = |name: &str, value: &str| crate::world::setting(name).unwrap().check(value);
        assert!(check("gun_shops", "sometimes").is_err());
        assert!(check("atms", "off").is_ok());
        assert!(check("phone", "off").is_ok());
        assert!(check("weapon_wheel", "often").is_err());
    }

    #[test]
    fn without_the_server_s_money_the_money_hud_is_off_whatever_was_set() {
        let on = Features::from_convars(&convars(&[("money_hud", "on")]));
        assert_eq!(on.switch(MONEY_HUD), Some(true));
        let off = on.with_money(false);
        assert_eq!(off.switch(MONEY_HUD), Some(false));
        let forced = Overrides::from([(MONEY_HUD, true)]);
        assert_eq!(off.with(&forced).switch(MONEY_HUD), Some(false));
        assert_eq!(on.with(&forced).switch(MONEY_HUD), Some(true));
        // The order a game is sent says so, and differs from the one before, so it is sent.
        let systems = |features: &Features| match features.order(1) {
            Order::Features(order) => order.systems[MONEY_HUD],
            other => panic!("{other:?}"),
        };
        assert!(!systems(&off));
        assert!(systems(&on));
        assert_ne!(on, off);
        // Back on, what the owner set is back.
        assert_eq!(on.with_money(true), on);
    }

    #[test]
    fn game_systems_read_their_defaults_and_their_set_values() {
        let features = Features::default();
        for (name, default) in SYSTEMS {
            assert_eq!(features.switch(name), Some(default), "{name}");
            if follows::follows(name) || !owner_sets(name) {
                continue;
            }
            assert_eq!(
                crate::world::default_of(name).as_deref(),
                Some(if default { "on" } else { "off" }),
                "{name}"
            );
        }
        // Today's behaviour stays the default; the character wheel is no switch at all.
        assert_eq!(features.switch("phone"), Some(true));
        assert_eq!(features.switch("character_wheel"), None);
        assert_eq!(features.switch("police"), Some(false));
        assert_eq!(features.switch("robberies"), Some(false));
        assert_eq!(features.switch("combat_roll"), Some(false));
        assert_eq!(features.switch("reduced_vehicle_damage"), Some(false));
        // The game's own Repair at its stations is not closed by default.
        assert_eq!(features.switch("vehicle_repair_service"), Some(true));
        let set = Features::from_convars(&convars(&[
            ("phone", "off"),
            ("police", "on"),
            ("money_hud", "0"),
        ]));
        assert_eq!(set.switch("phone"), Some(false));
        assert_eq!(set.switch("police"), Some(true));
        assert_eq!(set.switch("money_hud"), Some(false));
        assert_eq!(set.switch("map_revealed"), None);
    }

    #[test]
    fn stamina_is_the_game_s_own_unless_a_resource_changes_it() {
        let owner = Features::from_convars(&convars(&[("stamina", "off")]));
        assert_eq!(owner.switch("stamina"), Some(true));
        assert!(crate::world::setting("stamina").is_none());
        let theirs = owner.with(&Overrides::from([(overridable("stamina").unwrap(), false)]));
        assert_eq!(theirs.switch("stamina"), Some(false));
        // The story's doors are always open: nothing names a switch for them.
        assert_eq!(overridable("story_door_locks"), None);
        assert!(crate::world::setting("story_door_locks").is_none());
    }

    #[test]
    fn the_order_carries_every_game_system() {
        let features = Features::from_convars(&convars(&[("phone", "off")]));
        let Order::Features(sent) = features.order(5) else {
            panic!("the features' order");
        };
        assert_eq!(sent.schema, romevi_session::features::SCHEMA);
        assert_eq!(sent.systems.len(), SYSTEMS.len() + 6);
        assert!(sent.system(romevi_session::sky::ANNOUNCED));
        assert!(sent.system(switcher::ANNOUNCED));
        assert!(sent.system(apps::ANNOUNCED));
        assert!(sent.system(romevi_session::console::ANNOUNCED));
        assert!(sent.system(romevi_session::entity::FIGHTS_ANNOUNCED));
        assert!(sent.system(romevi_session::vehicle_parts::PARTS_ANNOUNCED));
        assert_eq!(features.switch(switcher::ANNOUNCED), None);
        assert!(!sent.system("phone"));
        for (name, default) in SYSTEMS.iter().skip(1) {
            assert_eq!(sent.system(name), *default, "{name}");
        }
    }

    #[test]
    fn the_vehicle_name_card_is_a_live_hud_switch_sent_to_every_game() {
        let setting = crate::world::setting("vehicle_name_hud").unwrap();
        assert_eq!(setting.place, place("hud", "vehicle_name"));
        assert_eq!(setting.when, crate::config::registry::When::Live);
        assert_eq!(setting.default, Value::Switch(true));
        let sent = |features: &Features| match features.order(1) {
            Order::Features(order) => order.systems.get("vehicle_name_hud").copied(),
            other => panic!("{other:?}"),
        };
        assert_eq!(sent(&Features::default()), Some(true));
        let off = Features::from_convars(&convars(&[("vehicle_name_hud", "off")]));
        assert_eq!(sent(&off), Some(false));
        // A resource may hide it for one player.
        let theirs = Features::default().with(&Overrides::from([("vehicle_name_hud", false)]));
        assert_eq!(sent(&theirs), Some(false));
    }

    #[test]
    fn a_player_s_overrides_win_over_the_owner_s_switches() {
        let owner = Features::from_convars(&convars(&[("atms", "off")]));
        let mut overrides = Overrides::new();
        overrides.insert(overridable("phone").unwrap(), false);
        overrides.insert(overridable("atms").unwrap(), true);
        let theirs = owner.with(&overrides);
        assert_eq!(theirs.switch("phone"), Some(false));
        assert_eq!(theirs.switch("atms"), Some(true));
        // Everything else as the owner set it, and the owner's own untouched.
        assert_eq!(theirs.switch("weapon_wheel"), Some(true));
        assert_eq!(owner.switch("phone"), Some(true));
        assert_eq!(owner.with(&Overrides::new()), owner);
        assert_eq!(theirs.switches().len(), PLACES.len() + SYSTEMS.len());
    }

    #[test]
    fn only_place_types_and_game_systems_may_be_overridden() {
        assert_eq!(overridable("phone"), Some("phone"));
        assert_eq!(overridable("gun_shops"), Some("gun_shops"));
        for other in [
            "map_revealed",
            "activities",
            "sv_maxclients",
            "",
            "Phone",
            "character_wheel",
            "name_plates",
        ] {
            assert_eq!(overridable(other), None, "{other}");
        }
        assert_eq!(closest_overridable("phnoe"), "phone");
        assert_eq!(closest_overridable("weapon_whel"), "weapon_wheel");
        assert_eq!(closest_overridable("atm"), "atms");
        assert_eq!(edit_distance("", "abc"), 3);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }
}
