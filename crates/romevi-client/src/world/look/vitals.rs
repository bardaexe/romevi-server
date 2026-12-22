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
