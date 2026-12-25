// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives held to the kind of entity their first argument must be: a person, a vehicle or an
//! object.
//!
//! Many natives take the entity they are given as the kind their type names and read that
//! kind's parts without a look: given a vehicle, a native for people reads a person's parts
//! that a vehicle does not have, and the game faults. A fault inside a native can leave the
//! game's native lock held, so the framework ends the game on one. Before a resource's call
//! runs, the game looks its first argument up ([`check_entity_kind`]'s `kind_of`), and an
//! entity that is clearly of another of the three kinds is refused. An entity the lookup does
//! not find, or finds of a kind that is none of the three, is left to the native.
//!
//! A native is held when the table types its first parameter `Ped`, `Vehicle` or `Object` and
//! a name agrees: the parameter's name, or a word of the native's own name, says that kind
//! ([`Native::first_entity_kind`]). A type no name agrees with may be the table's guess, and a
//! call the native would take is never refused on a guess.

use super::call::Call;
use super::kinds::Native;

/// A kind of entity a parameter may be held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityKind {
    /// A person or an animal (`Ped`).
    Ped,
    Vehicle,
    Object,
}

/// Why, in words for the script's author.
const WHY: &str = "the game reads the parts of the kind it takes, and faults on another kind";

impl EntityKind {
    /// The kind a parameter's type names, if it is one of the three.
    fn of_written(written: &str) -> Option<Self> {
        match written {
            "Ped" => Some(Self::Ped),
            "Vehicle" => Some(Self::Vehicle),
            "Object" => Some(Self::Object),
            _ => None,
        }
    }

    /// What a parameter of this kind may be called, in lower case: a part of its name is enough
    /// (`targetPed`, `veh`, `obj`).
    fn parameter_words(self) -> &'static [&'static str] {
        match self {
            Self::Ped => &[
                "ped", "player", "driver", "pilot", "horse", "animal", "victim", "speaker",
            ],
            Self::Vehicle => &["veh", "train", "plane", "boat", "wagon", "cart"],
            Self::Object => &["obj"],
        }
    }

    /// The words of a native's name that say this kind.
    fn native_words(self) -> &'static [&'static str] {
        match self {
            Self::Ped => &["PED", "PEDS"],
            Self::Vehicle => &["VEHICLE", "VEHICLES"],
            Self::Object => &["OBJECT", "OBJECTS"],
        }
    }

    /// Whether the native's name or the parameter's name says this kind.
    fn named_in(self, native: &str, parameter: &str) -> bool {
        let parameter = parameter.to_ascii_lowercase();
        self.parameter_words()
            .iter()
            .any(|word| parameter.contains(word))
            || native
                .split('_')
                .any(|word| self.native_words().contains(&word))
    }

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
        let first = self.parameters.first()?;
        let kind = EntityKind::of_written(first.written)?;
        kind.named_in(self.name, first.name).then_some(kind)
    }
}

/// Whether `call` of `native` from `resource` keeps to the kind its first argument must be:
/// `kind_of` says which of the three kinds the game finds for the argument's 16 bytes, or none
/// when it finds no entity or one of another kind (then the call goes on).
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
    let Some(found) = kind_of(u128::from(low) | u128::from(high) << 64) else {
        return Ok(());
    };
    if found == wanted {
        return Ok(());
    }
    let first = &native.parameters[0];
    Err(format!(
        "{}: argument 1 (`{} {}`) from {resource} is refused: it is {}, and this native takes {}: \
         {WHY}",
        native.name,
        first.written,
        first.name,
        found.noun(),
        wanted.noun()
    ))
}
