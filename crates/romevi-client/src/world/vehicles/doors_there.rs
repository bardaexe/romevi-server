// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which doors a copy has (protocol 42): the server carries thirty-two door bits, and a game opens,
//! shuts, reads and breaks only the doors its copy has.
//!
//! The game keeps a list of doors for a vehicle, each with its number, and every door native looks
//! its door up in that list by the number (title+0x51F88F0 and +0x99B8C0; read in the game's code):
//! a door the vehicle lacks is not found, whatever its number. The numbers go from 0 to 31: where
//! the game walks them all, it stops at 32. A door that is torn off stays in the list.
//!
//! A vehicle can be without the list for a while (`GET_NUMBER_OF_VEHICLE_DOORS` then gives 0, and
//! every door reads as shut, whole and not there), and a motorbike has none at all. So no list is no
//! answer: nothing is read off such a copy or done to it, it is asked again every [`ASK_AGAIN`], and
//! what it missed is made up for when its list is there ([`DoorsThere::came_late`]).

use std::time::{Duration, Instant};

use romevi_session::entity::door;
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, native};

/// The doors read of a car with no copy, as door bits: the four side doors, the hood and the boot
/// (0 to 5). Once it has a copy, every door it has is read.
pub(super) const SIX_DOORS: u32 = (1 << 6) - 1;
/// How often a copy without a list of doors is asked again.
pub(super) const ASK_AGAIN: Duration = Duration::from_secs(1);

/// The game's answers about a vehicle's doors; the tests give a fake.
pub(super) trait DoorCheck {
    /// How many doors `car`'s list has, 0 without a list; none when the game does not say.
    fn count(&mut self, car: u128) -> Option<i64>;
    /// Whether `car` has door `door`; none when the game does not say.
    fn has_door(&mut self, car: u128, door: u8) -> Option<bool>;
}

/// The doors `car` has, as door bits; none while the game has no list of them, or does not say.
pub(super) fn read(check: &mut impl DoorCheck, car: u128) -> Option<u32> {
    if check.count(car)? <= 0 {
        return None;
    }
    let mut there = 0;
    for n in 0..door::COUNT {
        if check.has_door(car, n)? {
            there |= 1 << n;
        }
    }
    Some(there)
}

/// The doors a copy has, as last read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct DoorsThere {
    /// The game entity and the repair count they were read for, and the doors.
    read: Option<(u128, u8, u32)>,
    /// The game entity that had no list when it was last asked, and when that was.
    waiting: Option<(u128, Instant)>,
    /// The list came after the copy had been without one, and nobody has made up for it yet.
    late: bool,
}

impl DoorsThere {
    /// The doors of copy `car` under repair count `repairs`: read once, and again for another
    /// game entity or after a repair; none while the game has no list of them.
    pub(super) fn of(
        &mut self,
        check: &mut impl DoorCheck,
        (car, repairs): (u128, u8),
        now: Instant,
    ) -> Option<u32> {
        if let Some((guid, count, there)) = self.read
            && guid == car
            && count == repairs
        {
            return Some(there);
        }
        let waited = self.waiting.filter(|(guid, _)| *guid == car);
        if waited.is_some_and(|(_, at)| now.saturating_duration_since(at) < ASK_AGAIN) {
            return None;
        }
        self.read = read(check, car).map(|there| (car, repairs, there));
        self.waiting = self.read.is_none().then_some((car, now));
        self.late = self.read.is_some() && waited.is_some();
        self.known(car)
    }

    /// [`Self::of`] the copy `vehicle` (as natives give it), asking the game.
    pub(super) fn of_vehicle(
        &mut self,
        game: &Game,
        vehicle: &Value,
        repairs: u8,
        now: Instant,
    ) -> Option<u32> {
        let car = super::copies::guid(vehicle)?;
        self.of(&mut GameDoors { game }, (car, repairs), now)
    }

    /// The doors of copy `car` as last read, without asking the game; none when they are not known.
    pub(super) fn known(&self, car: u128) -> Option<u32> {
        self.read
            .filter(|(guid, ..)| *guid == car)
            .map(|(.., there)| there)
    }

    /// Whether the copy's list came late, said once: the server's doors are put on it then.
    pub(super) fn came_late(&mut self) -> bool {
        std::mem::take(&mut self.late)
    }

    /// Whether `vehicle`, whose doors all read as shut, has lost its list: what was read of its
    /// doors is no answer then, and it is asked again.
    pub(super) fn lost(&mut self, game: &Game, vehicle: &Value, now: Instant) -> bool {
        super::copies::guid(vehicle)
            .is_some_and(|car| self.lost_by(&mut GameDoors { game }, car, now))
    }

    /// [`Self::lost`] of copy `car`, by `check`.
    pub(super) fn lost_by(&mut self, check: &mut impl DoorCheck, car: u128, now: Instant) -> bool {
        let lost = check.count(car).is_none_or(|count| count <= 0);
        if lost {
            (self.read, self.waiting) = (None, Some((car, now)));
        }
        lost
    }
}

/// The game behind [`DoorCheck`].
struct GameDoors<'g, 'a> {
    game: &'g Game<'a>,
}

impl DoorCheck for GameDoors<'_, '_> {
    fn count(&mut self, car: u128) -> Option<i64> {
        self.game
            .call(native!("GET_NUMBER_OF_VEHICLE_DOORS"), &[handle(car)])?
            .first()?
            .as_i64()
    }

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
