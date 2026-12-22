// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How full the streets may be: what the registry keeps and the games are told.
use romevi_session::entity::{Kind, status};
use std::time::Duration;

/// What one of the streets' own counts against: pedestrians, cars that drive, and parked cars,
/// each with limits of their own, so that a car park does not crowd the traffic out of a cell,
/// nor the traffic a car park.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lane {
    Walking,
    Driving,
    Parked,
}

impl Lane {
    /// The lane of an entity of `kind` whose body carries `flags`: a car flagged
    /// `status::PARKED` is parked. None for an object.
    pub(crate) fn of(kind: Kind, flags: u16) -> Option<Self> {
        match kind {
            Kind::Ped => Some(Self::Walking),
            Kind::Vehicle if flags & status::PARKED != 0 => Some(Self::Parked),
            Kind::Vehicle => Some(Self::Driving),
            Kind::Object => None,
        }
    }
}

/// How full the streets may be: a cell, and what one game simulates. All zero: the streets
/// are not shared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Limits {
    pub cell_peds: u16,
    pub cell_vehicles: u16,
    pub cell_parked: u16,
    pub player_peds: u16,
    pub player_vehicles: u16,
    pub player_parked: u16,
    /// A routing bucket without population: its streets are empty.
    pub closed: bool,
}

impl Limits {
    /// A routing bucket without population: nobody populates a cell, nothing is shared, and
    /// its games remove their own population.
    pub(crate) const CLOSED: Self = Self {
        cell_peds: 0,
        cell_vehicles: 0,
        cell_parked: 0,
        player_peds: 0,
        player_vehicles: 0,
        player_parked: 0,
        closed: true,
    };

    /// Whether the streets are shared at all: the owner's cell limits of pedestrians and cars,
    /// not a routing bucket's population (`street_cell_peds 0` and `street_cell_vehicles 0` turn
    /// sharing off, parked cars too, whatever a resource does to a bucket).
    pub(crate) fn on(&self) -> bool {
        self.cell_peds > 0 || self.cell_vehicles > 0
    }

    /// Whether games populate cells of the streets.
    pub(crate) fn populates(&self) -> bool {
        !self.closed && self.on()
    }

    /// A cell's limit and a game's, for `lane`.
    pub(crate) fn of(&self, lane: Lane) -> (usize, usize) {
        match lane {
            Lane::Walking => (self.cell_peds.into(), self.player_peds.into()),
            Lane::Driving => (self.cell_vehicles.into(), self.player_vehicles.into()),
            Lane::Parked => (self.cell_parked.into(), self.player_parked.into()),
        }
    }
}

/// How long what nobody uses stays, and how full the streets may be: the owner's convars.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Lifetimes {
    /// An abandoned entity (`vehicle_abandon_seconds`); none: for ever.
    pub abandon: Option<Duration>,
    /// A dead ped, and a wrecked car of the streets (`ped_dead_remove_seconds`); none: for ever.
    pub dead: Option<Duration>,
    /// The streets' limits, which games are told with their cells.
    pub streets: Limits,
    /// A broken or looted object of the map (`map_object_reset_seconds`); none: for ever.
    pub map_objects: Option<Duration>,
}

impl From<Option<Duration>> for Lifetimes {
    /// Abandonment alone; the dead stay, and the streets are empty.
    fn from(abandon: Option<Duration>) -> Self {
        Self {
            abandon,
            ..Self::default()
        }
    }
}
