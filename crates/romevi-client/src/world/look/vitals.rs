// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A new body keeps the health of the one the player leaves. A skin change gives the player a
//! newly made ped, which has its model's own health; the old one's health and maximum are put on
//! it. The game changes a body's health a moment after it becomes its player's (it takes some
//! off, and reads the player's maximum as a part of what was set), so the new body is read
//! again [`RECHECKS`] times, [`RECHECK_EVERY`] apart, and what the game took is set back. A hurt
//! after the last check stays.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::game::{Game, entity, native};

/// How long after a change, and between two checks, the new body is read again.
pub(crate) const RECHECK_EVERY: Duration = Duration::from_millis(300);
/// How many times the new body is read again after a change.
pub(crate) const RECHECKS: u32 = 3;

/// What the game takes off a health it was given, by rounding.
const ROUNDED_OFF: i64 = 1;
/// The frames after which that is looked at and given back: the first time as it was, then one more.
const LOOKED_AT: [u32; 3] = [2, 8, 20];

/// A body's health and its maximum, as the game reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Vitals {
    pub(crate) health: i64,
    pub(crate) max: i64,
}

/// What to set again on the new body after a reading: none when the game kept it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Correction {
    /// The maximum to set (what the game is given, not what it reads back).
    pub(crate) max: Option<i64>,
    pub(crate) health: Option<i64>,
}

/// A new body being checked after a change.
pub(super) struct Settling {
    ped: u128,
    wanted: Vitals,
    /// The maximum last given to the game.
    max_set: i64,
    checks_left: u32,
    next: Instant,
}

/// What to set again when `wanted` was given, the game reads `read`, and `max_set` is the
/// maximum last given. A maximum read otherwise than wanted is given again in proportion (the
/// game reads the player's maximum as a part of what is set); health the game took off is given
/// back, health it added is kept.
pub(crate) fn correction(wanted: Vitals, read: Vitals, max_set: i64) -> Correction {
    let max = (read.max > 0 && read.max != wanted.max).then(|| {
        let scaled = i128::from(max_set) * i128::from(wanted.max) / i128::from(read.max);
        i64::try_from(scaled).unwrap_or(i64::MAX).max(1)
    });
    let health = (read.health < wanted.health).then_some(wanted.health);
    Correction { max, health }
}

/// Whether a body's vitals are worth carrying to a new one: a living body with a maximum.
pub(crate) fn worth_keeping(vitals: Vitals) -> bool {
    vitals.health > 0 && vitals.max > 0
}

/// The health and maximum the game reads for `ped`.
pub(super) fn read(game: &Game, ped: &Value) -> Option<Vitals> {
    let health = game.int(native!("GET_ENTITY_HEALTH"), std::slice::from_ref(ped))?;
    let max = game.int(
        native!("GET_ENTITY_MAX_HEALTH"),
        &[ped.clone(), json!(false)],
    )?;
    Some(Vitals { health, max })
}

/// Put `vitals` on the new body `ped` the player was just moved into; it is checked again from
/// `now` on. None when there is nothing to keep.
pub(super) fn carry(game: &Game, ped: u128, vitals: Vitals, now: Instant) -> Option<Settling> {
    if !worth_keeping(vitals) {
        return None;
    }
    let value = entity(ped);
    set_max(game, &value, vitals.max);
    set_health(game, &value, vitals.health);
    tracing::info!(
        "look: the new body is given health {} of {}",
        vitals.health,
        vitals.max
    );
    Some(Settling {
        ped,
        wanted: vitals,
        max_set: vitals.max,
        checks_left: RECHECKS,
        next: now + RECHECK_EVERY,
    })
}

/// Once a frame: one check of the new body when it is due. False once the checks are done (or
/// the body is gone).
pub(super) fn settle(game: &Game, settling: &mut Settling, now: Instant) -> bool {
    if now < settling.next {
        return true;
    }
    if settling.checks_left == 0 || !game.valid(settling.ped) {
        return false;
    }
    settling.checks_left -= 1;
    settling.next = now + RECHECK_EVERY;
    let value = entity(settling.ped);
    let Some(read) = read(game, &value) else {
        return settling.checks_left > 0;
    };
    let fix = correction(settling.wanted, read, settling.max_set);
    if let Some(max) = fix.max {
        set_max(game, &value, max);
        settling.max_set = max;
    }
    if let Some(health) = fix.health {
        set_health(game, &value, health);
    }
    if fix != Correction::default() {
        tracing::info!(
            "look: the new body read health {} of {}; set again to {} of {} (maximum given {})",
            read.health,
            read.max,
            settling.wanted.health,
            settling.wanted.max,
            settling.max_set
        );
    }
    settling.checks_left > 0
}

/// The maximum of `old` on `ped`, who is to come after them, ahead of the change: the game takes one off
/// the health a frame after another maximum was set.
pub(super) fn prepare(game: &Game, ped: &Value, old: &Value) {
    let (Some(wanted), Some(has)) = (read(game, old), read(game, ped)) else {
        return;
    };
    if worth_keeping(wanted) && wanted.max != has.max {
        set_max(game, ped, wanted.max);
    }
}

/// `vitals` on `ped`, who is not the player: the game leaves theirs alone.
pub(super) fn give(game: &Game, ped: &Value, vitals: Vitals) {
    if !worth_keeping(vitals) {
        return;
    }
    if read(game, ped).is_none_or(|has| has.max != vitals.max) {
        set_max(game, ped, vitals.max);
    }
    set_health(game, ped, vitals.health);
}

/// Somebody just given their health, whom the game takes [`ROUNDED_OFF`] from on the next frame: it keeps
/// health as a part of the maximum and rounds that down. More than that is a hurt and stays.
pub(super) struct Rounded {
    ped: u128,
    wanted: Vitals,
    /// The frames since it was given.
    frames: u32,
}

impl Rounded {
    pub(super) fn new(ped: u128, wanted: Vitals) -> Self {
        Self {
            ped,
            wanted,
            frames: 0,
        }
    }

    /// The health to tell the server of `ped` when the game reads `health`: what the game rounded off is on
    /// its way back.
    pub(super) fn told(&self, ped: u128, health: f32) -> Option<f32> {
        let wanted = self.wanted.health as f32;
        (self.ped == ped && health > 0.0 && wanted - health == ROUNDED_OFF as f32).then_some(wanted)
    }

    /// One frame; false once it is over.
    pub(super) fn step(&mut self, game: &Game) -> bool {
        self.frames += 1;
        let ped = entity(self.ped);
        let over = LOOKED_AT.last().is_none_or(|&last| self.frames > last);
        if over || !worth_keeping(self.wanted) || !game.valid(self.ped) {
            return false;
        }
        let Some(turn) = LOOKED_AT.iter().position(|&frame| frame == self.frames) else {
            return true;
        };
        if let Some(health) =
            read(game, &ped).and_then(|now| given_back(self.wanted, now.health, turn))
        {
            set_health(game, &ped, health);
        }
        true
    }
}

/// What to set when `wanted` was given and `health` is read at the `turn`-th look: the same once more, then
/// one above it, which is rounded down to it.
fn given_back(wanted: Vitals, health: i64, turn: usize) -> Option<i64> {
    let short = health > 0 && wanted.health - health == ROUNDED_OFF;
    let above = i64::from(turn > 0) * ROUNDED_OFF;
    short.then(|| (wanted.health + above).min(wanted.max))
}

fn set_max(game: &Game, ped: &Value, max: i64) {
    game.run(native!("SET_PED_MAX_HEALTH"), &[ped.clone(), json!(max)]);
}

fn set_health(game: &Game, ped: &Value, health: i64) {
    game.run(
        native!("SET_ENTITY_HEALTH"),
        &[
            ped.clone(),
            json!(health),
            Value::Null,
            json!(false),
            json!(false),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_game_rounds_off_is_given_back_and_a_hurt_is_not() {
        let wanted = Vitals {
            health: 77,
            max: 200,
        };
        assert_eq!(given_back(wanted, 77, 0), None);
        assert_eq!(given_back(wanted, 76, 0), Some(77));
        assert_eq!(given_back(wanted, 76, 1), Some(78), "rounded down again");
        assert_eq!(given_back(wanted, 70, 1), None, "hurt");
        assert_eq!(given_back(wanted, 0, 1), None, "dead");
        let rounded = Rounded::new(5, wanted);
        assert_eq!(rounded.told(5, 76.0), Some(77.0));
        assert_eq!(rounded.told(5, 70.0), None, "hurt");
        assert_eq!(rounded.told(6, 76.0), None, "somebody else");
        let whole = Vitals {
            health: 200,
            max: 200,
        };
        assert_eq!(
            given_back(whole, 199, 2),
            Some(200),
            "never above the maximum"
        );
    }
}
