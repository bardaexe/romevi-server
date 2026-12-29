// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One personal vehicle as the server keeps it: whose it is, what it is, how it was last seen.

use std::collections::BTreeSet;

use romevi_session::condition::VehicleCondition;
use romevi_session::entity::FULL_HEALTH;
use romevi_session::plate::Plate;
use romevi_session::vehicle_look::VehicleLook;
use romevi_session::vehicle_parts::PartList;
use serde::{Deserialize, Serialize};

/// The longest name, in bytes.
pub(crate) const MAX_NAME: usize = 64;
/// The most of a resource's own data kept with one vehicle, in bytes of JSON.
pub(crate) const MAX_DATA: usize = 16 * 1024;
/// The most owners a list of who may enter names.
pub(crate) const MAX_ADMITTED: usize = 64;

/// Who may take a seat. The owner always may.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Access {
    #[default]
    Everyone,
    Owner,
    /// The owner and these, by the keys of [`crate::world::rules::vehicles::owners::owner_key`].
    Listed(BTreeSet<String>),
}

/// How it was when the server last saw it; what it comes back with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Condition {
    pub engine: f32,
    pub body: f32,
    /// 0 to 1; none: not known, so the game's own.
    pub fuel: Option<f32>,
    pub dirt: Option<f32>,
    pub doors_off: u32,
    pub tyres_burst: u8,
    pub windows_gone: u16,
    pub locked: bool,
    /// It was wrecked: it is not taken out again before it is repaired.
    pub destroyed: bool,
}

impl Default for Condition {
    fn default() -> Self {
        Self {
            engine: FULL_HEALTH,
            body: FULL_HEALTH,
            fuel: None,
            dirt: None,
            doors_off: 0,
            tyres_burst: 0,
            windows_gone: 0,
            locked: false,
            destroyed: false,
        }
    }
}

impl Condition {
    /// Whether every number is one the world takes.
    pub(crate) fn valid(&self) -> bool {
        let share = |level: Option<f32>| level.is_none_or(|level| (0.0..=1.0).contains(&level));
        let broken = VehicleCondition {
            doors_off: self.doors_off,
            tyres_burst: self.tyres_burst,
            windows_gone: self.windows_gone,
            repairs: 0,
        };
        (-4.0 * FULL_HEALTH..=FULL_HEALTH).contains(&self.engine)
            && (0.0..=FULL_HEALTH).contains(&self.body)
            && share(self.fuel)
            && share(self.dirt)
            && broken.valid()
    }

    /// Whole again: its fuel, its dirt and its lock stay.
    pub(crate) fn repair(&mut self) {
        *self = Self {
            fuel: self.fuel,
            dirt: self.dirt,
            locked: self.locked,
            ..Self::default()
        };
    }
}

/// A place a vehicle stands or is brought to.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Spot {
    pub position: [f32; 3],
    pub heading: f32,
    #[serde(default)]
    pub bucket: u32,
}

/// One vehicle. Its row in the world file is this as JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Record {
    /// Whose it is, by the key of [`crate::world::rules::vehicles::owners::owner_key`].
    pub owner: String,
    /// The model's key, as scripts write it (signed).
    pub model: i64,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub plate: Option<String>,
    /// The version of the model (0: its own) and the parts on it.
    #[serde(default)]
    pub preset: u32,
    #[serde(default)]
    pub parts: Vec<u32>,
    /// Everything on it as a game read it last, what its owner bought in the game's shops too; empty
    /// before the first reading.
    #[serde(default)]
    pub fitted: Vec<u32>,
    /// What a resource keeps with it, as JSON.
    #[serde(default)]
    pub data: Option<String>,
    /// Kept in the world file; otherwise gone with its owner.
    #[serde(default)]
    pub kept: bool,
    #[serde(default)]
    pub access: Access,
    #[serde(default)]
    pub condition: Condition,
    /// Where it was last seen.
    #[serde(default)]
    pub place: Option<Spot>,
}

impl Record {
    /// The look its copies get; none: the model's own.
    pub(crate) fn look(&self) -> Option<VehicleLook> {
        (self.preset != 0 || !self.parts.is_empty())
            .then(|| VehicleLook::new(self.preset, self.parts.clone()))
    }

    /// A script gives it this version and these parts instead of the ones it gave before.
    pub(crate) fn set_parts(&mut self, preset: u32, parts: Vec<u32>) {
        if preset == self.preset || preset == 0 {
            let before = &self.parts;
            self.fitted
                .retain(|part| !before.contains(part) || parts.contains(part));
        } else {
            // Another version brings its own kit.
            self.fitted.clear();
        }
        (self.preset, self.parts) = (preset, parts);
    }

    /// Who may take a seat, by key; none: everyone.
    pub(crate) fn admitted(&self) -> Option<BTreeSet<String>> {
        let mut admitted = match &self.access {
            Access::Everyone => return None,
            Access::Owner => BTreeSet::new(),
            Access::Listed(keys) => keys.clone(),
        };
        admitted.insert(self.owner.clone());
        Some(admitted)
    }

    /// Whether everything in it is within the limits. The class says the same in its own words
    /// first; this is for a file somebody edited and a caller's mistake.
    pub(crate) fn valid(&self) -> bool {
        let listed = match &self.access {
            Access::Listed(keys) => keys.len() <= MAX_ADMITTED,
            _ => true,
        };
        !self.owner.is_empty()
            && self.model != 0
            && listed
            && self.name.as_ref().is_none_or(|name| name.len() <= MAX_NAME)
            && self.data.as_ref().is_none_or(|data| data.len() <= MAX_DATA)
            && self
                .plate
                .as_ref()
                .is_none_or(|text| Plate::new(text).is_ok())
            && self.look().is_none_or(|look| look.check().is_ok())
            && (self.fitted.is_empty() || PartList(self.fitted.clone()).fits_one_vehicle())
            && self.condition.valid()
    }
}
