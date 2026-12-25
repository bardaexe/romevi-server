// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives a resource may give only an entity of their own kind that is in the player's game.
//!
//! A resource may ask nearly every native about whatever entity it has. The natives of [`HELD`]
//! take only a person, a vehicle or an object, whichever they are for: before a resource's call of
//! one, the game looks the first argument up ([`check_entity_kind`]'s `kind_of`).

use super::call::Call;
use super::kinds::Native;

/// A kind of entity a native is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityKind {
    /// A person or an animal (`Ped`).
    Ped,
    Vehicle,
    Object,
}

/// The natives held, and the kind each takes as its first argument.
pub const HELD: &[(&str, EntityKind)] = &[
    ("FORCE_PED_TO_OPEN_PARACHUTE", EntityKind::Ped),
    ("IS_USING_SLIPSTREAM", EntityKind::Ped),
    ("KNOCK_PED_OFF_VEHICLE", EntityKind::Ped),
    ("REPORT_POLICE_SPOTTED_PLAYER", EntityKind::Ped),
    ("_SET_PED_MELEE_ONLY", EntityKind::Ped),
    ("SET_TAXI_LIGHTS", EntityKind::Vehicle),
    ("SET_VEHICLE_TURRET_SPEED_THIS_FRAME", EntityKind::Vehicle),
    ("_TRIGGER_VEHICLE_ITEM_EVENT", EntityKind::Vehicle),
    ("SET_OBJECT_FORCE_VEHICLES_TO_AVOID", EntityKind::Object),
];

impl EntityKind {
    /// The kind in words: "a person", "a vehicle", "an object".
    pub fn noun(self) -> &'static str {
        match self {
            Self::Ped => "a person",
            Self::Vehicle => "a vehicle",
            Self::Object => "an object",
        }
    }
}

impl Native {
    /// The kind of entity a resource must give this native first, if it is held to one.
    pub fn first_entity_kind(&self) -> Option<EntityKind> {
        HELD.iter()
            .find(|(name, _)| *name == self.name)
            .map(|(_, kind)| *kind)
    }

    /// The rule in a sentence, for the reference; none for other natives.
    pub fn entity_kind_note(&self) -> Option<String> {
        let kind = self.first_entity_kind()?.noun();
        let first = self.parameters.first()?.name;
        Some(format!(
            "A resource may give `{first}` only {kind} that is in the player's game."
        ))
    }
}

/// Whether `call` of `native` from `resource` keeps to the kind its first argument must be:
/// `kind_of` says which of the three kinds the game finds for the argument's 16 bytes, or none.
pub fn check_entity_kind(
    resource: &str,
    native: &Native,
    call: &Call,
    kind_of: impl FnOnce(u128) -> Option<EntityKind>,
) -> Result<(), String> {
    let Some(wanted) = native.first_entity_kind() else {
        return Ok(());
    };
    let (Some(&low), Some(&high)) = (call.cells().first(), call.cells().get(1)) else {
        return Ok(());
    };
    if kind_of(u128::from(low) | u128::from(high) << 64) == Some(wanted) {
        return Ok(());
    }
    let first = &native.parameters[0];
    Err(format!(
        "{}: argument 1 (`{} {}`) from {resource} is refused: it is not {} in this player's game",
        native.name,
        first.written,
        first.name,
        wanted.noun()
    ))
}
