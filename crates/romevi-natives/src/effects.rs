// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a native does to a player or what carries them, as far as its name says: moves them,
//! heals them, arms them. The server tells its anti-cheat of a resource's natives by it, so a
//! resource's own work is never held against a player.
//!
//! The words of a native's name decide ([`WORDS`]), so a native the table gains later is known
//! without a list to keep. A native that changes something about a person or a vehicle and whose
//! name says nothing more counts as having every effect: too much rather than too little.

use super::kinds::Native;
use super::table;

/// A set of effects, as bits: also what the packet `script.effect` carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects(pub u16);

impl Effects {
    pub const NONE: Self = Self(0);
    /// Puts them somewhere else.
    pub const MOVES: Self = Self(1 << 0);
    /// Changes how fast or how they move.
    pub const VELOCITY: Self = Self(1 << 1);
    pub const HEALTH: Self = Self(1 << 2);
    pub const ARMOUR: Self = Self(1 << 3);
    /// Changes what hurts them.
    pub const INVINCIBLE: Self = Self(1 << 4);
    pub const VISIBLE: Self = Self(1 << 5);
    pub const WEAPON: Self = Self(1 << 6);
    pub const AMMO: Self = Self(1 << 7);
    pub const MODEL: Self = Self(1 << 8);
    pub const COLLISION: Self = Self(1 << 9);
    pub const CAMERA: Self = Self(1 << 10);
    /// Changes the vehicle they are in.
    pub const VEHICLE: Self = Self(1 << 11);
    pub const FROZEN: Self = Self(1 << 12);
    /// Every one of the above.
    pub const ALL: Self = Self((1 << 13) - 1);

    pub const fn and(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn is_none(self) -> bool {
        self.0 == 0
    }

    /// The effects of these bits; those that are none of them are left out.
    pub fn from_bits(bits: u16) -> Self {
        Self(bits & Self::ALL.0)
    }
}

/// A native whose name starts with one of these only reads.
const READS: &[&str] = &[
    "GET", "IS", "HAS", "DOES", "CAN", "ARE", "WAS", "DID", "HAVE", "QUERY", "COMPUTE", "FIND",
];

/// The namespaces whose natives reach a person or a vehicle.
const REACHING: &[&str] = &[
    "AITRANSPORT",
    "CAM",
    "CAMERA",
    "ENTITY",
    "FIRE",
    "INVENTORY",
    "MISC",
    "PED",
    "PERSCHAR",
    "PHYSICS",
    "PLAYER",
    "TASK",
    "VEHICLE",
    "WEAPON",
];

/// What a word in a native's name says it does.
const WORDS: &[(Effects, &[&str])] = &[
    (
        Effects::MOVES,
        &[
            "COORD", "COORDS", "POSITION", "TELEPORT", "WARP", "ATTACH", "ATTACHED", "DETACH",
            "INTO", "OUT", "OFF", "HEADING", "ROTATION", "TASK", "TASKS", "PLACE",
        ],
    ),
    (
        Effects::VELOCITY,
        &[
            "VELOCITY",
            "FORCE",
            "SPEED",
            "GRAVITY",
            "LAUNCH",
            "RATE",
            "BOOST",
            "NITROUS",
            "STAMINA",
            "POWER",
            "TORQUE",
            "JUMP",
            "PARACHUTE",
            "SLIDE",
            "MOVE",
            "MOVEMENT",
            "SPRINT",
            "SWIM",
            "RAGDOLL",
            "EXPLOSION",
            "FALL",
        ],
    ),
    (
        Effects::HEALTH,
        &[
            "HEALTH",
            "REVIVE",
            "RESURRECT",
            "RECHARGE",
            "KNOCKED",
            "DEATH",
            "KILL",
            "EXPLOSION",
            "FIRE",
        ],
    ),
    (Effects::ARMOUR, &["ARMOUR", "ARMOR"]),
    (
        Effects::INVINCIBLE,
        &[
            "INVINCIBLE",
            "PROOF",
            "PROOFS",
            "DAMAGE",
            "DAMAGED",
            "BULLETPROOF",
            "KILLED",
            "RAGDOLL",
            "DEFENSE",
        ],
    ),
    (
        Effects::VISIBLE,
        &["VISIBLE", "VISIBILITY", "ALPHA", "CONCEAL", "HIDE"],
    ),
    (
        Effects::WEAPON,
        &["WEAPON", "WEAPONS", "LOADOUT", "SHOOT", "ITEM"],
    ),
    (
        Effects::AMMO,
        &["AMMO", "CLIP", "RELOAD", "LOADOUT", "WEAPON", "ITEM"],
    ),
    (Effects::MODEL, &["MODEL", "OUTFIT"]),
    (Effects::COLLISION, &["COLLISION", "COLLISIONS", "COLLIDES"]),
    (Effects::CAMERA, &["CAM", "CAMS", "CAMERA"]),
    (
        Effects::VEHICLE,
        &["VEHICLE", "VEHICLES", "ENGINE", "TYRE", "HELI", "BOAT"],
    ),
    (Effects::FROZEN, &["FREEZE", "FROZEN"]),
];

/// The words of a native's name.
fn words(name: &str) -> impl Iterator<Item = &str> {
    name.split('_').filter(|word| !word.is_empty())
}

impl Native {
    /// What it does to a player or what carries them, as its name has it.
    pub fn effects(&self) -> Effects {
        *self.known.effects.get_or_init(|| self.effects_by_name())
    }

    /// [`effects`](Self::effects), worked out from the words of its name.
    pub(crate) fn effects_by_name(&self) -> Effects {
        let mut first = words(self.name);
        // Some names start with the table's own mark before their first word.
        let verb = match first.next() {
            Some("VI") => first.next(),
            verb => verb,
        };
        if !REACHING.contains(&self.namespace) || verb.is_some_and(|verb| READS.contains(&verb)) {
            return Effects::NONE;
        }
        let said = WORDS
            .iter()
            .filter(|(_, named)| words(self.name).any(|word| named.contains(&word)))
            .fold(Effects::NONE, |all, (effect, _)| all.and(*effect));
        let about_someone =
            || words(self.name).any(|word| ["PED", "PLAYER", "ENTITY"].contains(&word));
        // One that only answers something changes nothing worth a word in its name.
        match said.is_none() && self.result.is_none() && about_someone() {
            true => Effects::ALL,
            false => said,
        }
    }
}

/// The effects of the natives an in-game function's text names: every one, whether the code
/// reaches it or not. One reached through a name the code makes up cannot be seen here.
pub fn in_source(source: &str) -> Effects {
    let table = table::table();
    source
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| word.contains('_'))
        .filter_map(|word| table.find(word))
        .fold(Effects::NONE, |all, native| all.and(native.effects()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effects(name: &str) -> Effects {
        let native = table::table().find(name);
        native
            .unwrap_or_else(|| panic!("{name} is in the table"))
            .effects()
    }

    #[test]
    fn natives_that_move_or_protect_a_player_say_so() {
        for (name, effect) in [
            ("SET_ENTITY_COORDS", Effects::MOVES),
            ("SET_PED_INTO_VEHICLE", Effects::MOVES),
            ("ATTACH_ENTITY_TO_ENTITY", Effects::MOVES),
            ("START_PLAYER_TELEPORT", Effects::MOVES),
            ("SET_ENTITY_VELOCITY", Effects::VELOCITY),
            ("APPLY_FORCE_TO_ENTITY", Effects::VELOCITY),
            ("SET_VEHICLE_FORWARD_SPEED", Effects::VELOCITY),
            ("SET_PED_MOVE_RATE_OVERRIDE", Effects::VELOCITY),
            ("SET_ENTITY_HEALTH", Effects::HEALTH),
            ("RESURRECT_PED", Effects::HEALTH),
            ("SET_PED_ARMOUR", Effects::ARMOUR),
            ("SET_ENTITY_INVINCIBLE", Effects::INVINCIBLE),
            ("SET_PLAYER_INVINCIBLE", Effects::INVINCIBLE),
            ("SET_ENTITY_PROOFS", Effects::INVINCIBLE),
            ("SET_ENTITY_VISIBLE", Effects::VISIBLE),
            ("SET_ENTITY_ALPHA", Effects::VISIBLE),
            ("SET_CURRENT_PED_WEAPON", Effects::WEAPON),
            ("SET_AMMO_IN_CLIP", Effects::AMMO),
            ("SET_PLAYER_MODEL", Effects::MODEL),
            ("SET_ENTITY_COLLISION", Effects::COLLISION),
            ("RENDER_SCRIPT_CAMS", Effects::CAMERA),
            ("SET_VEHICLE_FIXED", Effects::VEHICLE),
            ("FREEZE_ENTITY_POSITION", Effects::FROZEN),
        ] {
            let found = effects(name);
            assert_eq!(found.0 & effect.0, effect.0, "{name}: {found:?}");
        }
    }

    #[test]
    fn natives_that_only_read_have_none() {
        for name in ["GET_ENTITY_COORDS", "GET_ENTITY_HEALTH", "PLAYER_PED_ID"] {
            assert!(effects(name).is_none(), "{name}");
        }
    }

    #[test]
    fn a_text_has_the_effects_of_the_natives_it_names() {
        let fly = "function() local ped = Native.Player.GET_PLAYER_PED(0)\n\
                   Native.Entity.SET_ENTITY_VELOCITY(ped, 0.0, 0.0, 9.0) end";
        assert_eq!(in_source(fly).0 & Effects::VELOCITY.0, Effects::VELOCITY.0);
        let reads = "function() return Native.Entity.GET_ENTITY_COORDS(1, true) end";
        assert!(in_source(reads).is_none());
        assert!(in_source("function() local my_own_name = 1 end").is_none());
    }

    #[test]
    fn bits_no_effect_has_are_left_out() {
        assert_eq!(Effects::from_bits(u16::MAX), Effects::ALL);
        assert_eq!(Effects::from_bits(1 << 15), Effects::NONE);
    }
}
