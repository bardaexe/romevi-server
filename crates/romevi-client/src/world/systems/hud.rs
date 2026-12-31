// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The parts of the game's own HUD that follow a game system: `money_hud` off takes the cash and
//! the bank off the HUD, `health_hud` off the health bar, `stamina` off the stamina bar; the focus bar is always hidden on a
//! server, where focus is always off ([`romevi_game::hud`]); `vehicle_name_hud` off the card with a car's make and name
//! ([`romevi_game::hud::vehicle_name`], whose count is learnt from the game the first time it is
//! read). Checked every [`HUD_EVERY`]: the game may make its HUD again (after a
//! load), and the check reads a few pointers. An element whose switch was never off is never
//! touched; each element's outcome is logged when it changes.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::hud::vehicle_name::Card;
use romevi_game::hud::{Applied, Element, Missing, State};
use romevi_session::features::Features;

use crate::game::Game;

/// How often the HUD is checked.
pub(super) const HUD_EVERY: Duration = Duration::from_secs(1);

/// What one check of an element came to, as the log tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// As wanted (already, or changed now).
    Done(State),
    Missing(Missing),
    Unexpected(u16),
    ReadOnly,
}

impl From<Applied> for Outcome {
    fn from(applied: Applied) -> Self {
        match applied {
            Applied::Already(state) | Applied::Changed(state) => Outcome::Done(state),
            Applied::Missing(missing) => Outcome::Missing(missing),
            Applied::Unexpected(count) => Outcome::Unexpected(count),
            Applied::ReadOnly => Outcome::ReadOnly,
        }
    }
}

/// The game system each element follows, by its setting's name; none for the focus bar,
/// always hidden.
pub(super) fn system(element: Element) -> Option<&'static str> {
    match element {
        Element::Cash | Element::Bank => Some("money_hud"),
        Element::Health => Some("health_hud"),
        Element::Stamina => Some("stamina"),
        Element::Focus => None,
    }
}

/// What `element` should be: hidden while its system is off, the focus bar always.
pub(super) fn wanted(features: &Features, element: Element) -> State {
    if system(element).is_some_and(|name| features.system(name)) {
        State::Shown
    } else {
        State::Hidden
    }
}

/// Whether `element` is checked now: always while it should be hidden; to be shown, only once
/// this game has touched it (`last`).
pub(super) fn due(want: State, last: Option<Outcome>) -> bool {
    want == State::Hidden || last.is_some()
}

/// The game system of the card with a car's make and name.
pub(super) const VEHICLE_NAME_SYSTEM: &str = "vehicle_name_hud";
/// The card's name, for the log.
const VEHICLE_NAME: &str = "vehicle name card";

/// What the card should be: hidden while its system is off.
pub(super) fn vehicle_name_wanted(features: &Features) -> State {
    if features.system(VEHICLE_NAME_SYSTEM) {
        State::Shown
    } else {
        State::Hidden
    }
}

/// The log's line for `element`'s outcome.
pub(super) fn line(element: Element, outcome: Outcome) -> String {
    part_line(element.name(), system(element), outcome)
}

/// The log's line for the card's outcome.
pub(super) fn vehicle_name_line(outcome: Outcome) -> String {
    part_line(VEHICLE_NAME, Some(VEHICLE_NAME_SYSTEM), outcome)
}

/// The log's line for the outcome of the part called `name`, which follows `system`.
fn part_line(name: &str, system: Option<&str>, outcome: Outcome) -> String {
    let why = |state: &str| {
        system.map_or_else(
            || "on a server".to_owned(),
            |system| format!("{system} {state}"),
        )
    };
    match outcome {
        Outcome::Done(State::Hidden) => format!("systems: hud: {name} hidden ({})", why("off")),
        Outcome::Done(_) => format!(
            "systems: hud: {name} given back to the game ({})",
            why("on")
        ),
        Outcome::Missing(missing) => format!("systems: hud: {name} not reached yet: {missing}"),
        Outcome::Unexpected(count) => format!(
            "systems: hud: {name} left alone: its condition count is {count}, neither the game's \
             nor 0"
        ),
        Outcome::ReadOnly => format!("systems: hud: {name} left alone: its memory is read-only"),
    }
}

/// When the HUD was last checked, each element's last outcome (in [`Element::ALL`]'s order), and
/// the card's last outcome and its count as learnt from the game (kept when leaving a server).
struct Checked {
    at: Option<Instant>,
    outcomes: [Option<Outcome>; Element::ALL.len()],
    vehicle_name: Option<Outcome>,
    card: Card,
}

static CHECKED: Mutex<Checked> = Mutex::new(Checked {
    at: None,
    outcomes: [None; Element::ALL.len()],
    vehicle_name: None,
    card: Card::new(),
});

/// Once a frame in free roam: every [`HUD_EVERY`], each element as its system says.
pub(super) fn tick(game: &Game, features: &Features, now: Instant) {
    let Ok(mut checked) = CHECKED.lock() else {
        return;
    };
    if checked
        .at
        .is_some_and(|at| now.saturating_duration_since(at) < HUD_EVERY)
    {
        return;
    }
    checked.at = Some(now);
    for (index, element) in Element::ALL.into_iter().enumerate() {
        let want = wanted(features, element);
        let last = checked.outcomes[index];
        if !due(want, last) {
            continue;
        }
        // SAFETY: the systems' step runs once a frame on the game's main thread, inside the
        // framework's script scope (`frame/schedule.rs`).
        let outcome =
            Outcome::from(unsafe { romevi_game::hud::apply(game.image(), element, want) });
        if last != Some(outcome) {
            tracing::info!("{}", line(element, outcome));
        }
        checked.outcomes[index] = Some(outcome);
    }
    vehicle_name_tick(game, features, &mut checked);
}

/// The card with a car's make and name, as its system says, under the elements' own rule: touched
/// only while it should be hidden or once this game has touched it.
fn vehicle_name_tick(game: &Game, features: &Features, checked: &mut Checked) {
    let want = vehicle_name_wanted(features);
    let last = checked.vehicle_name;
    if !due(want, last) {
        return;
    }
    // SAFETY: the systems' step runs once a frame on the game's main thread, inside the
    // framework's script scope (`frame/schedule.rs`).
    let applied =
        unsafe { romevi_game::hud::vehicle_name::apply(game.image(), &mut checked.card, want) };
    let outcome = Outcome::from(applied);
    if last != Some(outcome) {
        tracing::info!("{}", vehicle_name_line(outcome));
    }
    checked.vehicle_name = Some(outcome);
}

/// Leaving the server for another (a switch): each part of the HUD this game hid is given
/// back to the game, and nothing is checked any more.
pub(super) fn leave(game: &Game) {
    let Ok(mut checked) = CHECKED.lock() else {
        return;
    };
    for (index, element) in Element::ALL.into_iter().enumerate() {
        if checked.outcomes[index] == Some(Outcome::Done(State::Hidden)) {
            // SAFETY: the switch's world stage runs on the game's main thread, inside the
            // framework's script scope (`frame/schedule.rs`).
            let outcome = unsafe { romevi_game::hud::apply(game.image(), element, State::Shown) };
            tracing::info!("{}", line(element, Outcome::from(outcome)));
        }
        checked.outcomes[index] = None;
    }
    if checked.vehicle_name == Some(Outcome::Done(State::Hidden)) {
        // SAFETY: as above.
        let applied = unsafe {
            romevi_game::hud::vehicle_name::apply(game.image(), &mut checked.card, State::Shown)
        };
        tracing::info!("{}", vehicle_name_line(Outcome::from(applied)));
    }
    checked.vehicle_name = None;
    checked.at = None;
}

/// Whether a part of the HUD is hidden for a server.
pub(super) fn holds() -> bool {
    let hidden = Some(Outcome::Done(State::Hidden));
    CHECKED
        .lock()
        .is_ok_and(|checked| checked.outcomes.contains(&hidden) || checked.vehicle_name == hidden)
}
