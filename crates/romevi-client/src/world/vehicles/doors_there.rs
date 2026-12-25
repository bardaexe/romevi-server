// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which doors a copy has (protocol 42): the server carries sixteen door bits, and a game opens,
//! shuts, reads and breaks only the doors its copy has.
//!
//! The four side doors, the hood and the boot (0 to 5) are always among them, as they were
//! before protocol 42: the game is asked only about the further doors, 6 to 15, with
//! `_DOES_VEHICLE_HAVE_DOOR`, once per copy and again after a repair. A further door counts only
//! when the game says yes; while it says nothing, a copy has the six alone. Whether the game's
//! door natives bound the door number they are given, and the highest number a model has, still
//! need checking in the game.

use romevi_session::entity::door;
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, native};

/// The doors every copy has, as door bits: the four side doors, the hood and the boot (0 to 5),
/// the doors every protocol before 42 synced.
pub(super) const SIX_DOORS: u16 = (1 << FIRST_FURTHER) - 1;
/// The first of a vehicle's further doors (a van's or a truck's rear doors), which the game is
/// asked about.
const FIRST_FURTHER: u8 = 6;

/// The game's answer whether a vehicle has a door; the tests give a fake.
pub(super) trait DoorCheck {
    /// Whether `car` has door `door`; none when the game does not say.
    fn has_door(&mut self, car: u128, door: u8) -> Option<bool>;
}

/// The doors `car` has, as door bits: [`SIX_DOORS`] and each further door the game says it has;
/// none when the game does not say for one of them.
pub(super) fn read(check: &mut impl DoorCheck, car: u128) -> Option<u16> {
    let mut there = SIX_DOORS;
    for n in FIRST_FURTHER..door::COUNT {
        if check.has_door(car, n)? {
            there |= 1 << n;
        }
    }
    Some(there)
}

/// The doors a copy has, as last read: the game entity and the repair count they were read for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct DoorsThere {
    read: Option<(u128, u8, u16)>,
}

impl DoorsThere {
    /// The doors of copy `car` under repair count `repairs`: read once, and again for another
    /// game entity or after a repair; [`SIX_DOORS`] while the game does not say.
    pub(super) fn of(&mut self, check: &mut impl DoorCheck, car: u128, repairs: u8) -> u16 {
        if let Some((guid, count, there)) = self.read
            && guid == car
            && count == repairs
        {
            return there;
        }
        match read(check, car) {
            Some(there) => {
                self.read = Some((car, repairs, there));
                there
            }
            None => SIX_DOORS,
        }
    }

    /// [`Self::of`] the copy `vehicle` (as natives give it), asking the game.
    pub(super) fn of_vehicle(&mut self, game: &Game, vehicle: &Value, repairs: u8) -> u16 {
        match super::copies::guid(vehicle) {
            Some(car) => self.of(&mut GameDoors { game }, car, repairs),
            None => SIX_DOORS,
        }
    }

    /// The doors of copy `car` as last read, without asking the game: [`SIX_DOORS`] when they
    /// were not read for it.
    pub(super) fn known(&self, car: u128) -> u16 {
        self.read
            .filter(|(guid, ..)| *guid == car)
            .map_or(SIX_DOORS, |(.., there)| there)
    }
}

/// The game behind [`DoorCheck`].
pub(super) struct GameDoors<'g, 'a> {
    pub(super) game: &'g Game<'a>,
}

impl DoorCheck for GameDoors<'_, '_> {
    fn has_door(&mut self, car: u128, door: u8) -> Option<bool> {
        self.game
            .call(
                native!("_DOES_VEHICLE_HAVE_DOOR"),
                &[handle(car), json!(door)],
            )?
            .first()?
            .as_bool()
    }
}
