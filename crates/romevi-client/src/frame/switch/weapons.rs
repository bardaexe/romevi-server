// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weapons a server gave stay with it: the next one starts from what it gives itself, and would be
//! told of the rounds in them as found. The same holds for what the player carries in their story, when they
//! join a server from it in the running game ([`super::entering`]); the story keeps it, as nothing is saved.
//!
//! What the server gave is asked of the inventory, melee weapons too: in a car the ped shows none of it.
//! What the player found is read at the points a weapon can be at ([`POINTS`]). Each that takes ammunition
//! has its rounds set to none and is taken out of the inventory. One that takes none is left: it may be
//! no weapon at all, such as the bare hands.

use std::collections::BTreeSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::game::disarm::{self, Step, Taking};
use crate::game::{Game, native};

/// The attach points `GET_CURRENT_PED_WEAPON` answers for: the bits of the mask 0x60F it tests
/// (docs/design/NATIVES-TRACED.md).
const POINTS: [i64; 6] = [0, 1, 2, 3, 9, 10];
/// How long it may take: a weapon still there then stays, without rounds.
const LIMIT: Duration = Duration::from_secs(6);
/// How many looks in a row must find nothing: the game puts another weapon in hand a moment after one goes.
const CLEAN_LOOKS: u8 = 10;

/// The taking while a switch puts the world back; `None` otherwise.
static TAKING: Mutex<Option<Weapons>> = Mutex::new(None);

fn taking() -> MutexGuard<'static, Option<Weapons>> {
    TAKING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The player leaves the server: what they carry is taken over the next frames.
pub(super) fn leave(_game: &Game) {
    *taking() = Some(Weapons {
        given: disarm::take_given(),
        ..Weapons::default()
    });
}

/// Once a frame while the world is put back.
pub(super) fn tick(game: &Game) {
    let mut taking = taking();
    if taking
        .as_mut()
        .is_some_and(|weapons| weapons.step(game, Instant::now()))
    {
        *taking = None;
    }
}

/// Whether a weapon is still being taken.
pub(super) fn holds() -> bool {
    taking().is_some()
}

/// The weapons being taken.
#[derive(Default)]
pub(super) struct Weapons {
    began: Option<Instant>,
    /// What the server gave, not asked for yet.
    given: BTreeSet<u32>,
    seen: BTreeSet<u32>,
    taking: Vec<Taking>,
    clean: u8,
}

impl Weapons {
    /// One frame at `now`: whether it is done.
    pub(super) fn step(&mut self, game: &Game, now: Instant) -> bool {
        let began = *self.began.get_or_insert(now);
        let Some(handle) = game.ped().as_ref().and_then(guid) else {
            return self.done(began, now);
        };
        let given = std::mem::take(&mut self.given);
        for weapon in &given {
            crate::combat::ammo::empty(game, *weapon);
        }
        let mut new: Vec<u32> = given
            .into_iter()
            .filter(|weapon| self.seen.insert(*weapon))
            .collect();
        new.extend(
            POINTS
                .iter()
                .filter_map(|point| weapon_at(game, *point))
                .filter(|weapon| self.seen.insert(*weapon))
                .filter(|weapon| crate::combat::ammo::empty(game, *weapon)),
        );
        for weapon in &new {
            tracing::info!("switch: the weapon {weapon:08X} is taken");
        }
        self.taking
            .extend(new.into_iter().map(|weapon| Taking::new(weapon, handle)));
        self.taking
            .retain_mut(|taking| taking.run(game, now) == Step::Going);
        self.done(began, now)
    }

    fn done(&mut self, began: Instant, now: Instant) -> bool {
        if !self.taking.is_empty() {
            self.clean = 0;
        } else {
            self.clean = self.clean.saturating_add(1);
        }
        if self.clean >= CLEAN_LOOKS {
            return true;
        }
        let late = now.saturating_duration_since(began) >= LIMIT;
        if late {
            tracing::warn!("switch: {} weapons stay, without rounds", self.taking.len());
        }
        late
    }
}

fn guid(value: &Value) -> Option<u128> {
    u128::from_str_radix(value.as_str()?, 16).ok()
}

fn weapon_at(game: &Game, point: i64) -> Option<u32> {
    let held = game.call(
        native!("GET_CURRENT_PED_WEAPON"),
        &[
            game.ped()?,
            json!({"out": "int"}),
            json!(point),
            json!(false),
        ],
    )?;
    Some(held.get(1)?.as_i64()? as u32).filter(|weapon| *weapon != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIFLE: u32 = 0x1B06_D571;

    #[test]
    fn it_ends_after_several_looks_that_find_nothing_or_at_its_limit() {
        let start = Instant::now();
        let mut weapons = Weapons::default();
        for _ in 1..CLEAN_LOOKS {
            assert!(!weapons.done(start, start));
        }
        weapons.taking.push(Taking::new(RIFLE, 0xA1));
        assert!(!weapons.done(start, start), "one is still being taken");
        assert!(weapons.done(start, start + LIMIT));
        weapons.taking.clear();
        for _ in 1..CLEAN_LOOKS {
            assert!(!weapons.done(start, start));
        }
        assert!(weapons.done(start, start));
    }
}
