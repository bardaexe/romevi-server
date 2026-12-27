// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A siren on a copy: what to tell the game when its driver's game switches the siren on or off,
//! or its sound off or on with its lights left on (protocol 43, [`status::SIREN_MUTED`]). Pure:
//! the steps come in order, and [`super::lights`] runs each as its native.
//!
//! A copy is driven by nobody of this game, so the siren is switched on with the game's two
//! overrides for a car without a driver of its own first, and those are taken back when it goes
//! off, and when the copy is handed to this game or left to it ([`taken_back`]). The switch is
//! written only when the siren goes on or off: written again, a siren starts over. Which native
//! starts the lights and the sound on a copy needs checking in the game (see [`Step::Switch`]).

use romevi_session::entity::status;

/// The siren pattern [`Step::Pattern`] sets when the siren goes on: the first of the game's
/// patterns (the game takes 0 to 5).
pub(super) const PATTERN_FIRST: i32 = 1;
/// The siren pattern [`Step::Pattern`] sets when the siren goes off.
pub(super) const PATTERN_OFF: i32 = 0;

/// One thing to tell the game of a copy's siren, as the native that does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// `SET_VEHICLE_HAS_MUTED_SIRENS`: its sound off (true) or on.
    Muted(bool),
    /// `SET_SIREN_WITH_NO_DRIVER`: it sounds with nobody at the wheel.
    WithoutDriver(bool),
    /// `SET_SIREN_BYPASS_MP_DRIVER_CHECK`: it sounds whoever is at the wheel.
    PastDriverCheck(bool),
    /// The switch: `_SET_VEHICLE_SPECIAL_LIGHTS` as the natives table names it. It is reported to
    /// be the emergency lights and siren switch; that it starts both on a copy needs checking in
    /// the game.
    Switch(bool),
    /// `_SET_EMERGENCY_VEHICLE_SIREN_STATE`: this pattern, at once.
    Pattern(i32),
}

/// The steps that switch a copy's siren on, its sound off when `muted`.
fn on(muted: bool) -> Vec<Step> {
    vec![
        Step::Muted(muted),
        Step::WithoutDriver(true),
        Step::PastDriverCheck(true),
        Step::Switch(true),
        Step::Pattern(PATTERN_FIRST),
    ]
}

/// The game's overrides on a copy given back: its sound on, and none for a car without a driver.
fn overrides_off() -> [Step; 3] {
    [
        Step::Muted(false),
        Step::WithoutDriver(false),
        Step::PastDriverCheck(false),
    ]
}

/// The steps that switch a copy's siren off and give the overrides back.
fn off() -> Vec<Step> {
    let mut steps = vec![Step::Switch(false), Step::Pattern(PATTERN_OFF)];
    steps.extend(overrides_off());
    steps
}

/// What to tell the game so a copy shows the siren of `wanted` ([`status`] flags), `written`
/// being what was last written to it (none for a new copy). `on_here` says whether the game shows
/// the siren on the copy now: asked only of a new copy whose driver's siren is off, so a copy
/// with no siren is told nothing.
pub(super) fn steps(
    written: Option<u16>,
    wanted: u16,
    on_here: impl FnOnce() -> bool,
) -> Vec<Step> {
    let wanted_on = wanted & status::SIREN != 0;
    let muted = wanted & status::SIREN_MUTED != 0;
    let Some(before) = written else {
        return if wanted_on {
            on(muted)
        } else if on_here() {
            off()
        } else {
            Vec::new()
        };
    };
    match (before & status::SIREN != 0, wanted_on) {
        (false, true) => on(muted),
        (true, false) => off(),
        (true, true) if (before & status::SIREN_MUTED != 0) != muted => vec![Step::Muted(muted)],
        _ => Vec::new(),
    }
}

/// What to tell the game when a copy stops following its driver's game (this game drives it
/// now, it is wrecked, or this game keeps it), `written` being what was last written to it: the
/// overrides back, if its siren was on. The switch is left as it is: a siren left on stays on.
pub(super) fn taken_back(written: Option<u16>) -> Vec<Step> {
    if written.is_some_and(|flags| flags & status::SIREN != 0) {
        overrides_off().to_vec()
    } else {
        Vec::new()
    }
}
