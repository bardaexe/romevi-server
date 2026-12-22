// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's own character on a server, every frame:
//!
//! - `stamina` off: the character's stamina drain is made 0 and spent stamina is refilled (the
//!   game's scripts may drain it past the multiplier). On again, the drain the game had is given
//!   back.
//! - Focus, the special ability that slows the world around the player, is always off on a
//!   server (no player may slow a shared world; there is no switch): both of the character's
//!   ability slots are disabled wherever the game has one enabled. The shared clock keeps time
//!   at full speed whatever asks it to slow; this takes the ability itself away.
//!
//! What this changed is kept per character: a new character (another ped) starts as the game
//! made it. `_GET_STAMINA_DEPLETION_MULTIPLIER`, `_SET_STAMINA_DEPLETION_MULTIPLIER`,
//! `_GET_PED_STAMINA`, `_GET_PED_MAX_STAMINA`, `_RESTORE_PED_STAMINA` and
//! `_SPECIAL_ABILITY_SET_DISABLED` carry names others proposed; what they do needs checking in
//! the game.

use std::sync::Mutex;

use romevi_session::features::Features;
use serde_json::{Value, json};

use crate::game::{Game, native};

/// The drain that keeps stamina from running out.
pub(super) const NO_DRAIN: f32 = 0.0;
/// The special ability slots a character has (the game disables both to turn focus off).
pub(super) const ABILITY_SLOTS: [i64; 2] = [0, 1];

/// What this game changed on one character.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Changed {
    pub ped: Value,
    /// The drain the game had before it was made [`NO_DRAIN`].
    pub drain: Option<f32>,
    /// The ability slots this disabled, per [`ABILITY_SLOTS`].
    pub disabled: [bool; ABILITY_SLOTS.len()],
    /// What was last logged: stamina on.
    pub logged: Option<bool>,
}

static CHANGED: Mutex<Option<Changed>> = Mutex::new(None);

/// How much stamina to give back to a character at `value` of `maximum`; none when it is full or
/// a reading makes no sense.
pub(super) fn refill(maximum: f32, value: f32) -> Option<f32> {
    (maximum.is_finite() && maximum > 0.0 && value.is_finite() && value >= 0.0 && value < maximum)
        .then_some(maximum - value)
}

/// The log's line for the stamina switch; focus is always off.
pub(super) fn line(stamina: bool) -> String {
    let stamina = if stamina {
        "the game's own"
    } else {
        "unlimited, its bar hidden"
    };
    format!("systems: stamina {stamina}; focus off on a server, its bar hidden")
}

/// The record of `ped`: the one kept, or a new one when the kept one is another character's.
pub(super) fn record_for(kept: Option<Changed>, ped: &Value) -> Changed {
    match kept {
        Some(changed) if changed.ped == *ped => changed,
        _ => Changed {
            ped: ped.clone(),
            ..Changed::default()
        },
    }
}

/// Stamina as the switch says: no drain and full, or the drain given back.
fn stamina(game: &Game, changed: &mut Changed, on: bool) {
    let ped = changed.ped.clone();
    if on {
        if let Some(drain) = changed.drain.take() {
            game.run(
                native!("_SET_STAMINA_DEPLETION_MULTIPLIER"),
                &[ped, json!(drain)],
            );
        }
        return;
    }
    let drain = game.float(
        native!("_GET_STAMINA_DEPLETION_MULTIPLIER"),
        std::slice::from_ref(&ped),
    );
    if let Some(drain) = drain.filter(|drain| drain.is_finite() && *drain != NO_DRAIN)
        && game.run(
            native!("_SET_STAMINA_DEPLETION_MULTIPLIER"),
            &[ped.clone(), json!(NO_DRAIN)],
        )
    {
        changed.drain.get_or_insert(drain);
    }
    let maximum = game.float(native!("_GET_PED_MAX_STAMINA"), std::slice::from_ref(&ped));
    let value = game.float(native!("_GET_PED_STAMINA"), std::slice::from_ref(&ped));
    if let Some(amount) = maximum.zip(value).and_then(|(max, now)| refill(max, now)) {
        game.run(native!("_RESTORE_PED_STAMINA"), &[ped, json!(amount)]);
    }
}

/// Focus off: each slot the game has enabled is disabled.
fn focus_off(game: &Game, changed: &mut Changed) {
    let ped = changed.ped.clone();
    for (slot, disabled) in ABILITY_SLOTS.iter().zip(changed.disabled.iter_mut()) {
        if game.bool(
            native!("IS_SPECIAL_ABILITY_ENABLED"),
            &[ped.clone(), json!(slot)],
        ) && game.run(
            native!("_SPECIAL_ABILITY_SET_DISABLED"),
            &[ped.clone(), json!(slot), json!(true)],
        ) {
            *disabled = true;
        }
    }
}

/// Once a frame in free roam: the character's stamina as the switch says, and focus off.
pub(super) fn tick(game: &Game, features: &Features) {
    let stamina_on = features.system("stamina");
    let Ok(mut kept) = CHANGED.lock() else {
        return;
    };
    let Some(ped) = game.ped() else {
        return;
    };
    let mut changed = record_for(kept.take(), &ped);
    stamina(game, &mut changed, stamina_on);
    focus_off(game, &mut changed);
    if changed.logged != Some(stamina_on) {
        tracing::info!("{}", line(stamina_on));
        changed.logged = Some(stamina_on);
    }
    *kept = Some(changed);
}

/// Leaving the server for another (a switch): the character's stamina drain is given back,
/// and the focus slots this game disabled are enabled again.
pub(super) fn leave(game: &Game) {
    let Ok(mut kept) = CHANGED.lock() else {
        return;
    };
    let Some(mut changed) = kept.take() else {
        return;
    };
    stamina(game, &mut changed, true);
    for (slot, disabled) in ABILITY_SLOTS.iter().zip(changed.disabled) {
        if disabled {
            game.run(
                native!("_SPECIAL_ABILITY_SET_DISABLED"),
                &[changed.ped.clone(), json!(slot), json!(false)],
            );
        }
    }
}

/// Whether this game changed the character for a server.
pub(super) fn holds() -> bool {
    CHANGED.lock().is_ok_and(|changed| changed.is_some())
}
