// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every part of the framework that changes the game's code, in one list: what a start into a server
//! places before the game runs, and what a join from single player places in the running game
//! (`docs/design/ROMEVI-MOD.md`, "Joining from single player"). Only the frame driver is apart: the
//! first at a start, the last in a running game.
//!
//! A part passes everything on until a server says otherwise: so it is before the server lets the
//! player in, and so it stays when the join does not come about and the story goes on.

use std::time::Instant;

use romevi_game::image::Image;

use super::setup;

/// Whether a part goes into the running game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InPlace {
    Placed,
    /// The saves: placed before all else, and proven.
    First,
    /// Left out, and why.
    LeftOut(&'static str),
}

/// A part that changes the game's code.
pub(super) struct Part {
    pub(super) name: &'static str,
    /// Places it, and says in the log what came of it.
    install: fn(&'static Image),
    pub(super) in_place: InPlace,
}

const fn part(name: &'static str, install: fn(&'static Image), in_place: InPlace) -> Part {
    Part {
        name,
        install,
        in_place,
    }
}

/// The parts, in the order a start places them.
pub(super) const PARTS: [Part; 17] = [
    // The game's own bug a resource's `GET_CLOSEST_VEHICLE` would reach.
    part(
        "closest vehicle",
        setup::repair_closest_vehicle,
        InPlace::Placed,
    ),
    // The game's save requests are refused, hooks or not.
    part("saves", setup::refuse_saves, InPlace::First),
    // The development probe (never on for players): settled before the start hook and the crash
    // guards are in place (one guard is the probe's).
    part("development probe", setup::configure_probe, InPlace::Placed),
    // The game's own crash guards and the shared clock's hooks, hooks or not.
    part("crash guards and clock", setup::guard, InPlace::Placed),
    part("fuel", setup::install_fuel, InPlace::Placed),
    // Reduced vehicle damage, the kill shot and crash cameras and their settings' rows: the
    // game's own until this game is in a server's world.
    part(
        "game settings",
        crate::frame::game_settings::install,
        InPlace::Placed,
    ),
    // The game's aim help: the player's own until a server says otherwise.
    part(
        "aim assist",
        crate::frame::aim_assist::install,
        InPlace::Placed,
    ),
    part("script starts", setup::watch_script_starts, InPlace::Placed),
    // The server's `unlock_...` settings: nothing is open until a server says so.
    part("unlocks", setup::install_unlocks, InPlace::Placed),
    // Weapons fall as the game has it until a server's `weapon_drops` says otherwise.
    part("weapon drops", setup::install_weapon_drops, InPlace::Placed),
    // The join's loading screen held until the player is in place, unless the switch is off.
    part(
        "loading screen",
        setup::install_join_hold,
        InPlace::LeftOut("the game took its loading screen down long ago; the cover is the screen"),
    ),
    // The key prompts show the player's own keys, unless the switch is off.
    part(
        "key prompts",
        crate::prompts::install,
        InPlace::LeftOut(
            "the game hands its icon movie over once, as it starts; the runtime's prompts stay",
        ),
    ),
    // The game's own phone for server resources, unless the switch is off.
    part("phone", setup::install_phone, InPlace::Placed),
    // Pages on the screens of the game's props: nothing is followed until a resource asks.
    part(
        "model screens",
        setup::install_model_screens,
        InPlace::Placed,
    ),
    // Resources' text in the game's fonts, which are read as the game opens them.
    part(
        "text on the screen",
        setup::install_screen_text,
        InPlace::LeftOut("the game opened its fonts long ago, once, as it started"),
    ),
    part("pause menu", setup::install_pause_menu, InPlace::Placed),
    // The game hooks and the body pose hooks, each only when its switch says so.
    part("game hooks", setup::install_hooks, InPlace::Placed),
];

/// Place every part, before the game runs.
pub(super) fn at_start(image: &'static Image) {
    for part in &PARTS {
        (part.install)(image);
    }
}

/// Place the saves' part in the running game.
pub(super) fn saves_first(image: &'static Image) {
    for part in PARTS.iter().filter(|part| part.in_place == InPlace::First) {
        (part.install)(image);
    }
}

/// Place the others that go into the running game, each with its time in the log.
pub(super) fn in_the_running_game(image: &'static Image) {
    for part in &PARTS {
        match part.in_place {
            InPlace::First => {}
            InPlace::LeftOut(why) => {
                tracing::info!("join in place: {} is left out: {why}", part.name);
            }
            InPlace::Placed => {
                let began = Instant::now();
                (part.install)(image);
                tracing::info!(
                    "join in place: {} placed in {} ms",
                    part.name,
                    began.elapsed().as_millis()
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_part_has_a_name_of_its_own_and_the_saves_alone_go_first() {
        let names: BTreeSet<&str> = PARTS.iter().map(|part| part.name).collect();
        assert_eq!(names.len(), PARTS.len());
        let first: Vec<&str> = PARTS
            .iter()
            .filter(|part| part.in_place == InPlace::First)
            .map(|part| part.name)
            .collect();
        assert_eq!(first, ["saves"]);
    }

    #[test]
    fn what_only_a_start_can_place_is_left_out_with_its_reason() {
        let left_out: Vec<&str> = PARTS
            .iter()
            .filter(|part| matches!(part.in_place, InPlace::LeftOut(why) if !why.is_empty()))
            .map(|part| part.name)
            .collect();
        assert_eq!(
            left_out,
            ["loading screen", "key prompts", "text on the screen"]
        );
    }
}
