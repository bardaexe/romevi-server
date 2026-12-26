// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared peds that fall and that leave their seat. The game that simulates one says both with its
//! reports (`ped::LIMP`, `ped::UNSEATED`); every other game's copy lies while it lies, and has no seat
//! once the server freed it.

use romevi_session::entity::ped;
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, limp, motion};

/// A seat, as the copies have it: the vehicle in this game, and which.
type Seat = Option<(u128, i8)>;

/// What a copy did of it so far.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Falls {
    /// Simulated here: the seat it was last seen in.
    sat: Seat,
    /// Simulated elsewhere: it was knocked down here.
    down: bool,
}

impl Falls {
    /// Whether one simulated here, whose seat is `seat` as the server has it, is out of it: it sat there
    /// and now it is `inside` no vehicle.
    fn unseated(&mut self, seat: Seat, inside: bool) -> bool {
        if inside || seat.is_none() {
            self.sat = seat;
            return false;
        }
        self.sat == seat
    }

    /// Whether one simulated elsewhere goes down (`Some(true)`) or gets up now, `limp` as its game says.
    fn turn(&mut self, limp: bool) -> Option<bool> {
        (std::mem::replace(&mut self.down, limp) != limp).then_some(limp)
    }
}

/// The flags of a report of `ped`, simulated here, whose seat is `seat` as the server has it.
pub(super) fn told(game: &Game, falls: &mut Falls, ped: &Value, seat: Seat) -> u16 {
    let inside = seat.is_some() && super::riding::in_a_vehicle(game, ped);
    let mut flags = 0;
    if falls.unseated(seat, inside) {
        flags |= ped::UNSEATED;
    }
    if motion::limp(game, ped) {
        flags |= ped::LIMP;
    }
    flags
}

/// A copy another game simulates falls and gets up as that game says (`flags`). Whether it lies.
pub(super) fn follow(game: &Game, falls: &mut Falls, ped: &Value, flags: u16) -> bool {
    let lies = flags & ped::LIMP != 0 && flags & ped::DEAD == 0;
    match falls.turn(lies) {
        Some(true) => {
            limp::allow(game, ped);
            limp::fall(game, ped);
        }
        Some(false) => limp::get_up(game, ped),
        None => {}
    }
    lies
}

/// A copy another game simulates is out of its seat: out of the vehicle at once.
pub(super) fn out(game: &Game, ped: &Value) {
    game.run(
        native!("CLEAR_PED_TASKS_IMMEDIATELY"),
        &[ped.clone(), json!(false), json!(false)],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR: Seat = Some((7, -1));

    #[test]
    fn one_that_never_sat_is_not_thrown_off_and_one_that_did_is() {
        let mut falls = Falls::default();
        assert!(!falls.unseated(CAR, false), "still getting in");
        assert!(!falls.unseated(CAR, true));
        assert!(falls.unseated(CAR, false), "thrown off");
        assert!(falls.unseated(CAR, false), "said until the server frees it");
        assert!(!falls.unseated(None, false), "freed");
        assert!(!falls.unseated(CAR, false), "seated again: getting in");
    }

    #[test]
    fn another_seat_is_not_left_by_leaving_the_first() {
        let mut falls = Falls::default();
        falls.unseated(CAR, true);
        assert!(!falls.unseated(Some((8, 0)), false));
    }

    #[test]
    fn a_copy_goes_down_once_and_gets_up_once() {
        let mut falls = Falls::default();
        assert_eq!(falls.turn(false), None);
        assert_eq!(falls.turn(true), Some(true));
        assert_eq!(falls.turn(true), None);
        assert_eq!(falls.turn(false), Some(false));
    }
}
