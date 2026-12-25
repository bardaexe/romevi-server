// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A weapon taken out of a ped of this game: asked of the game until the ped has it no more. The
//! game carries each removal out a moment after it is asked, a ped may have the same weapon more
//! than once (given again after a spawn), and the game may refuse for a while.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use romevi_game::entities::weapons::take::{self, Taken};
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, native};

/// How long the game gets to carry a removal out before it is asked again.
const ASK_EVERY: Duration = Duration::from_millis(250);
/// How often it is asked before the weapon is left where it is.
const MOST_ASKS: u32 = 20;

/// The weapons this server gave the player: in a car the game names none that they carry.
static GIVEN: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

/// The server gives the player `weapon`.
pub(crate) fn given(weapon: u32) {
    let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
    given.insert(weapon);
}

/// What the server gave, once: the player leaves it.
pub(crate) fn take_given() -> BTreeSet<u32> {
    std::mem::take(&mut *GIVEN.lock().unwrap_or_else(PoisonError::into_inner))
}

/// One weapon being taken from one ped.
#[derive(Clone, Debug)]
pub(crate) struct Taking {
    pub(crate) weapon: u32,
    pub(crate) ped: u128,
    asked: u32,
    next: Option<Instant>,
}

/// Where a taking stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Go on in a later frame.
    Going,
    /// The ped does not have the weapon.
    Gone,
    /// The game never took it.
    GivenUp,
}

impl Taking {
    pub(crate) fn new(weapon: u32, ped: u128) -> Self {
        Self {
            weapon,
            ped,
            asked: 0,
            next: None,
        }
    }

    /// One frame of it at `now`: `ask` asks the game to take one of the weapon, when it is time.
    pub(crate) fn step(&mut self, now: Instant, ask: impl FnOnce() -> Taken) -> Step {
        if self.next.is_some_and(|next| now < next) {
            return Step::Going;
        }
        if ask() == Taken::None {
            return Step::Gone;
        }
        self.asked += 1;
        self.next = Some(now + ASK_EVERY);
        if self.asked >= MOST_ASKS {
            Step::GivenUp
        } else {
            Step::Going
        }
    }

    /// [`Taking::step`] in the game: the weapon is put away first when it is in hand.
    pub(crate) fn run(&mut self, game: &Game, now: Instant) -> Step {
        if !take::supported(game.image()) {
            return Step::GivenUp;
        }
        let (weapon, ped) = (self.weapon, self.ped);
        let step = self.step(now, || {
            put_away(game, &handle(ped), weapon);
            // SAFETY: `Game` is only made inside the script scope on the main thread, the
            // functions were checked just above, and `ped` is a ped of this game.
            unsafe { take::take(game.image(), ped, weapon) }
        });
        match step {
            Step::Going => {}
            Step::Gone => tracing::info!("weapon {weapon:08X} taken"),
            Step::GivenUp => tracing::info!("weapon {weapon:08X} not taken: the game keeps it"),
        }
        step
    }
}

/// `ped` holds nothing when it holds `weapon`.
fn put_away(game: &Game, ped: &Value, weapon: u32) {
    let held = game
        .call(
            native!("GET_CURRENT_PED_WEAPON"),
            &[ped.clone(), json!({"out": "int"}), json!(0), json!(false)],
        )
        .and_then(|results| results.get(1)?.as_i64());
    if held.map(|held| held as u32) != Some(weapon) {
        return;
    }
    let unarmed = game.int(
        native!("_GET_DEFAULT_UNARMED_WEAPON_HASH"),
        std::slice::from_ref(ped),
    );
    if let Some(unarmed) = unarmed {
        super::arming::select(game, ped, unarmed as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIFLE: u32 = 0x1B06_D571;
    const PED: u128 = 0xA1;

    #[test]
    fn what_a_server_gave_is_known_once_when_the_player_leaves_it() {
        given(RIFLE);
        given(RIFLE);
        assert!(take_given().contains(&RIFLE));
        assert!(!take_given().contains(&RIFLE));
    }

    #[test]
    fn a_weapon_is_asked_for_until_the_ped_has_none_left() {
        let start = Instant::now();
        let mut taking = Taking::new(RIFLE, PED);
        // The ped has it twice: given again after a spawn.
        assert_eq!(taking.step(start, || Taken::Asked), Step::Going);
        // The game gets its moment before it is asked again.
        let too_soon = || -> Taken { panic!("asked too soon") };
        assert_eq!(taking.step(start, too_soon), Step::Going);
        assert_eq!(taking.step(start + ASK_EVERY, || Taken::Asked), Step::Going);
        assert_eq!(
            taking.step(start + 2 * ASK_EVERY, || Taken::None),
            Step::Gone
        );
        // One the ped never had is gone at once.
        assert_eq!(
            Taking::new(RIFLE, PED).step(start, || Taken::None),
            Step::Gone
        );
    }

    #[test]
    fn a_game_that_always_refuses_is_not_asked_for_ever() {
        let start = Instant::now();
        let mut taking = Taking::new(RIFLE, PED);
        for ask in 1..MOST_ASKS {
            assert_eq!(
                taking.step(start + ask * ASK_EVERY, || Taken::Refused),
                Step::Going
            );
        }
        assert_eq!(
            taking.step(start + MOST_ASKS * ASK_EVERY, || Taken::Refused),
            Step::GivenUp
        );
    }
}
