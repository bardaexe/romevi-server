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
//! Leaving a server, what the game refuses to take back is kept and tried again once a frame
//! ([`give_back`]), up to [`GIVE_BACK_TRIES`]; a character that is gone has nothing to give back.
//!
//! What this changed is kept per character: a new character (another ped) starts as the game
//! made it. `_GET_STAMINA_DEPLETION_MULTIPLIER`, `_SET_STAMINA_DEPLETION_MULTIPLIER`,
//! `_GET_PED_STAMINA`, `_GET_PED_MAX_STAMINA`, `_RESTORE_PED_STAMINA` and
//! `_SPECIAL_ABILITY_SET_DISABLED` carry names others proposed; what they do needs checking in
//! the game.

use std::sync::Mutex;

use romevi_session::features::Features;
use serde_json::Value;

use super::body_game::GameCharacter;
use crate::game::Game;

/// The drain that keeps stamina from running out.
pub(super) const NO_DRAIN: f32 = 0.0;
/// The special ability slots a character has (the game disables both to turn focus off).
pub(super) const ABILITY_SLOTS: [i64; 2] = [0, 1];
/// How many frames a give-back the game refuses is tried, from leaving a server, before it is let
/// go: about ten seconds at sixty frames a second, inside the switch's limit for putting the world
/// back (a slower game reaches that limit first, and the switch restarts the game instead).
pub(super) const GIVE_BACK_TRIES: u32 = 600;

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
    /// Since leaving the server: the tries to give it back so far. None while on a server.
    pub leaving: Option<u32>,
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

/// The game's calls on the local character, as the step makes them; the tests give a fake.
pub(super) trait Character {
    /// The local player's ped.
    fn ped(&mut self) -> Option<Value>;
    /// The character's stamina drain.
    fn drain(&mut self, ped: &Value) -> Option<f32>;
    /// Set the character's stamina drain; whether the game took it.
    fn set_drain(&mut self, ped: &Value, drain: f32) -> bool;
    /// The character's stamina and its maximum.
    fn stamina(&mut self, ped: &Value) -> (Option<f32>, Option<f32>);
    fn restore_stamina(&mut self, ped: &Value, amount: f32);
    fn ability_enabled(&mut self, ped: &Value, slot: i64) -> bool;
    /// Disable or enable one ability slot; whether the game took it.
    fn set_ability_disabled(&mut self, ped: &Value, slot: i64, disabled: bool) -> bool;
    /// Whether the ped is still in the game.
    fn exists(&mut self, ped: &Value) -> bool;
}

/// Stamina as the switch says: no drain and full, or the drain given back (kept until the game
/// takes it).
fn stamina(character: &mut impl Character, changed: &mut Changed, on: bool) {
    let ped = changed.ped.clone();
    if on {
        if let Some(drain) = changed.drain
            && character.set_drain(&ped, drain)
        {
            changed.drain = None;
        }
        return;
    }
    if let Some(drain) = character
        .drain(&ped)
        .filter(|drain| drain.is_finite() && *drain != NO_DRAIN)
        && character.set_drain(&ped, NO_DRAIN)
    {
        changed.drain.get_or_insert(drain);
    }
    let (value, maximum) = character.stamina(&ped);
    if let Some(amount) = maximum.zip(value).and_then(|(max, now)| refill(max, now)) {
        character.restore_stamina(&ped, amount);
    }
}

/// Focus off: each slot the game has enabled is disabled.
fn focus_off(character: &mut impl Character, changed: &mut Changed) {
    let ped = changed.ped.clone();
    for (slot, disabled) in ABILITY_SLOTS.iter().zip(changed.disabled.iter_mut()) {
        if character.ability_enabled(&ped, *slot)
            && character.set_ability_disabled(&ped, *slot, true)
        {
            *disabled = true;
        }
    }
}

/// One frame of the step on what is `kept`: the character's stamina as the switch says, and
/// focus off.
pub(super) fn step(character: &mut impl Character, kept: &mut Option<Changed>, stamina_on: bool) {
    let Some(ped) = character.ped() else {
        return;
    };
    let mut changed = record_for(kept.take(), &ped);
    // Back on a server before the last one's give-back ended: what is kept is the game's own.
    changed.leaving = None;
    stamina(character, &mut changed, stamina_on);
    focus_off(character, &mut changed);
    if changed.logged != Some(stamina_on) {
        tracing::info!("{}", line(stamina_on));
        changed.logged = Some(stamina_on);
    }
    *kept = Some(changed);
}

/// One try to give back what was changed on the character: the drain, and each disabled slot
/// enabled. Whether anything is still to give back.
fn give_back_once(character: &mut impl Character, changed: &mut Changed) -> bool {
    stamina(character, changed, true);
    for (slot, disabled) in ABILITY_SLOTS.iter().zip(changed.disabled.iter_mut()) {
        if *disabled && character.set_ability_disabled(&changed.ped, *slot, false) {
            *disabled = false;
        }
    }
    changed.drain.is_some() || changed.disabled.contains(&true)
}

/// One try for a record left behind: none once it is given back, its character is gone, or its
/// tries are spent.
fn try_give_back(character: &mut impl Character, mut changed: Changed) -> Option<Changed> {
    if !character.exists(&changed.ped) || !give_back_once(character, &mut changed) {
        return None;
    }
    let tries = changed.leaving.unwrap_or(0) + 1;
    if tries >= GIVE_BACK_TRIES {
        tracing::warn!(
            "systems: the game refused to take the stamina drain or focus back {tries} times; let go"
        );
        return None;
    }
    changed.leaving = Some(tries);
    Some(changed)
}

/// Leaving the server, on what is `kept`: the drain given back and the disabled slots enabled;
/// what the game refused stays kept for [`retry`].
pub(super) fn left(character: &mut impl Character, kept: &mut Option<Changed>) {
    if let Some(changed) = kept.take() {
        *kept = try_give_back(character, changed);
    }
}

/// Once a frame after leaving, on what is `kept`: what the game refused is tried again. Nothing
/// kept makes no call.
pub(super) fn retry(character: &mut impl Character, kept: &mut Option<Changed>) {
    if let Some(changed) = kept.take_if(|changed| changed.leaving.is_some()) {
        *kept = try_give_back(character, changed);
    }
}

/// Once a frame in free roam: the character's stamina as the switch says, and focus off.
pub(super) fn tick(game: &Game, features: &Features) {
    let stamina_on = features.system("stamina");
    let Ok(mut kept) = CHANGED.lock() else {
        return;
    };
    step(&mut GameCharacter { game }, &mut kept, stamina_on);
}

/// Leaving the server for another (a switch): the character's stamina drain is given back,
/// and the focus slots this game disabled are enabled again; what the game refused is tried
/// again by [`give_back`].
pub(super) fn leave(game: &Game) {
    let Ok(mut kept) = CHANGED.lock() else {
        return;
    };
    left(&mut GameCharacter { game }, &mut kept);
}

/// Once a frame while the world is put back: what the game refused when leaving is tried again.
pub(super) fn give_back(game: &Game) {
    let Ok(mut kept) = CHANGED.lock() else {
        return;
    };
    retry(&mut GameCharacter { game }, &mut kept);
}

/// Whether this game changed the character for a server, or has yet to give it back.
pub(super) fn holds() -> bool {
    CHANGED.lock().is_ok_and(|changed| changed.is_some())
}
