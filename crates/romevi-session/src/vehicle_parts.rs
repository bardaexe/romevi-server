// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Everything fitted on a shared vehicle, the same for every player: its paint, finish, livery, wheels,
//! interior, tints, lights and body parts. The game holds all of these as parts, one in each slot of the
//! vehicle, each the 32-bit hash of one of its vehicle mod items; it has no colour numbers.
//!
//! The game that simulates a vehicle says what is on it (`vehicle.parts`), once it is settled and
//! whenever that changed there, for example in one of the game's own shops. The server keeps the list,
//! and what resources changed since ([`VehicleFitting`]), and tells the games that show the vehicle.
//!
//! Older games and servers never hear of it, so the protocol's number stays: a server that has it
//! names [`PARTS_ANNOUNCED`] among the features' systems; only a game that finds it there answers
//! `vehicle.parts.support`, and only a game that answered is sent the order
//! [`crate::order::VehicleParts`]. It gets no [`crate::order::VehicleLooks`], which every other game
//! still does.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::vehicle_look::MAX_VEHICLE_LOOK_PARTS;

/// The name a server that shares them adds to the features' systems.
pub const PARTS_ANNOUNCED: &str = "vehicle_parts";

/// The layers of livery a vehicle has a slot for.
pub const LIVERY_LAYERS: usize = 2;

/// The bytes of one part.
const PART_BYTES: usize = size_of::<u32>();

/// A list of parts, on the wire as base64 of four bytes each, lowest first: a vehicle has some 140, and
/// a street's vehicles are all told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartList(pub Vec<u32>);

impl PartList {
    /// Whether these can be the parts on one vehicle: some, at most [`MAX_VEHICLE_LOOK_PARTS`], none 0,
    /// none twice. Which slot each takes is the game's own catalog's to say.
    pub fn fits_one_vehicle(&self) -> bool {
        let mut sorted = self.0.clone();
        sorted.sort_unstable();
        (1..=MAX_VEHICLE_LOOK_PARTS).contains(&sorted.len())
            && sorted[0] != 0
            && sorted.windows(2).all(|pair| pair[0] != pair[1])
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for PartList {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = self.0.iter().flat_map(|part| part.to_le_bytes()).collect();
        serializer.serialize_str(&STANDARD_NO_PAD.encode(bytes))
    }
}

impl<'de> Deserialize<'de> for PartList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let text = String::deserialize(deserializer)?;
        let bytes = STANDARD_NO_PAD.decode(text).map_err(D::Error::custom)?;
        let (parts, rest) = bytes.as_chunks::<PART_BYTES>();
        if !rest.is_empty() || parts.len() > MAX_VEHICLE_LOOK_PARTS {
            return Err(D::Error::custom("not a list of a vehicle's parts"));
        }
        Ok(Self(
            parts.iter().map(|part| u32::from_le_bytes(*part)).collect(),
        ))
    }
}

/// What one vehicle has fitted, as the server tells it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VehicleFitting {
    pub entity: u32,
    /// Raised each time a resource changes the vehicle's parts. The game that simulates the vehicle
    /// names it with what it reads, so a reading from before the change is let go.
    pub revision: u32,
    /// The version of the model (the game's preset); 0 keeps the one the vehicle has.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub preset: u32,
    /// Everything on it, as its simulating game read it last; empty while none has. A slot no part of
    /// the list takes is empty.
    #[serde(default, skip_serializing_if = "PartList::is_empty")]
    pub fitted: PartList,
    /// What resources fitted since, each over what `fitted` has in its slot,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<u32>,
    /// ... and what they took off since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<u32>,
}

/// What the game that simulates a vehicle read on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FittedReading {
    pub entity: u32,
    /// The [`VehicleFitting::revision`] it had fitted before it read; 0 when it was told none.
    #[serde(default)]
    pub revision: u32,
    pub parts: PartList,
    /// Which of `parts` are its liveries, by layer; 0 for none. The server does not know each
    /// livery of each model.
    #[serde(default)]
    pub liveries: [u32; LIVERY_LAYERS],
}

impl FittedReading {
    /// Whether this can be what a vehicle has on.
    pub fn check(&self) -> bool {
        self.parts.fits_one_vehicle()
            && self
                .liveries
                .iter()
                .all(|livery| *livery == 0 || self.parts.0.contains(livery))
    }
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_parts_travels_as_text_and_a_broken_one_is_refused() {
        let parts = PartList(vec![0xFDB5_08CB, 1]);
        let text = serde_json::to_string(&parts).unwrap();
        assert_eq!(text, "\"ywi1/QEAAAA\"");
        assert_eq!(serde_json::from_str::<PartList>(&text).unwrap(), parts);
        assert_eq!(
            serde_json::from_str::<PartList>("\"\"").unwrap(),
            PartList::default()
        );
        assert!(serde_json::from_str::<PartList>("\"ywi1\"").is_err());
        assert!(serde_json::from_str::<PartList>("\"!\"").is_err());
        let over = PartList((1..=MAX_VEHICLE_LOOK_PARTS as u32 + 1).collect());
        let text = serde_json::to_string(&over).unwrap();
        assert!(serde_json::from_str::<PartList>(&text).is_err());
    }

    #[test]
    fn a_reading_is_some_parts_each_once_with_its_liveries_among_them() {
        let reading = |parts: &[u32], liveries| FittedReading {
            parts: PartList(parts.to_vec()),
            liveries,
            ..FittedReading::default()
        };
        assert!(reading(&[5, 6], [0, 0]).check());
        assert!(reading(&[5, 6], [6, 0]).check());
        assert!(!reading(&[5, 6], [7, 0]).check());
        assert!(!reading(&[], [0, 0]).check());
        assert!(!reading(&[5, 0], [0, 0]).check());
        assert!(!reading(&[5, 6, 5], [0, 0]).check());
    }
}
