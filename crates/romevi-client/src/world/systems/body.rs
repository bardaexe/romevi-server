// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game systems of the player's own character, every frame:
//!
//! - `stamina` off: the character's stamina drain is made 0 and spent stamina is refilled (the
//!   game's scripts may drain it past the multiplier). On again, the drain the game had is given
//!   back.
//! - `focus` off: both of the character's special ability slots are disabled where the game had
//!   them enabled. On again, the slots this disabled are enabled again.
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
    /// What was last logged: stamina on, focus on.
    pub logged: Option<(bool, bool)>,
}

static CHANGED: Mutex<Option<Changed>> = Mutex::new(None);

/// How much stamina to give back to a character at `value` of `maximum`; none when it is full or
/// a reading makes no sense.
pub(super) fn refill(maximum: f32, value: f32) -> Option<f32> {
    (maximum.is_finite() && maximum > 0.0 && value.is_finite() && value >= 0.0 && value < maximum)
        .then_some(maximum - value)
}

/// The log's line for the two switches.
pub(super) fn line(stamina: bool, focus: bool) -> String {
    let state = |on: bool, off: &'static str| if on { "the game's own" } else { off };
    format!(
        "systems: stamina {}; focus {}",
        state(stamina, "unlimited, its bar hidden"),
        state(focus, "off, its bar hidden")
    )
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

/// Focus as the switch says: each enabled slot disabled, or those this disabled enabled again.
fn focus(game: &Game, changed: &mut Changed, on: bool) {
    let ped = changed.ped.clone();
    for (slot, disabled) in ABILITY_SLOTS.iter().zip(changed.disabled.iter_mut()) {
        let set = |off: bool| {
            game.run(
                native!("_SPECIAL_ABILITY_SET_DISABLED"),
                &[ped.clone(), json!(slot), json!(off)],
            )
        };
        if on {
            if *disabled && set(false) {
                *disabled = false;
            }
        } else if game.bool(
            native!("IS_SPECIAL_ABILITY_ENABLED"),
            &[ped.clone(), json!(slot)],
        ) && set(true)
        {
            *disabled = true;
        }
    }
}

/// Whether there is anything to do: a switch is off, or this game changed something to give
/// back.
fn busy(kept: Option<&Changed>, stamina: bool, focus: bool) -> bool {
    !stamina
        || !focus
        || kept.is_some_and(|changed| changed.drain.is_some() || changed.disabled.contains(&true))
}

/// Once a frame in free roam: the character's stamina and focus as the switches say.
pub(super) fn tick(game: &Game, features: &Features) {
    let (stamina_on, focus_on) = (features.system("stamina"), features.system("focus"));
    let Ok(mut kept) = CHANGED.lock() else {
        return;
    };
    if !busy(kept.as_ref(), stamina_on, focus_on) {
        return;
    }
    let Some(ped) = game.ped() else {
        return;
    };
    let mut changed = record_for(kept.take(), &ped);
    stamina(game, &mut changed, stamina_on);
    focus(game, &mut changed, focus_on);
    if changed.logged != Some((stamina_on, focus_on)) {
        tracing::info!("{}", line(stamina_on, focus_on));
        changed.logged = Some((stamina_on, focus_on));
    }
    *kept = Some(changed);
}
