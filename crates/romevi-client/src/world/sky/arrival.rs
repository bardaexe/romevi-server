// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The second half of the way for a game that starts on a server: under the loading screen the game started
//! with the camera goes up over the player, and from there it comes down.

use std::time::Instant;

use crate::game::Game;
use crate::game::natives::script_camera;

use super::live::{self, facts};
use super::rule::Act;
use super::sky;

/// How far the start of a game on a server is ([`arrive`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arrival {
    Waits,
    /// The way's own loading screen is up: the one the game started with is to go, in this frame.
    TakesOver,
    /// The world may be seen: the camera is above, or a resource has one of its own, or none came.
    Above,
}

/// The game started on a server, its own loading screen is still up and all else is ready: the camera
/// goes up under it, over the player (`stands`: at their spawn, else a resource holds that). Called every
/// frame until it is above.
pub(crate) fn arrive(game: &Game, stands: bool) -> Arrival {
    let now = Instant::now();
    let mut sky = sky();
    if sky.rule.is_arriving() {
        return if sky.rule.takes_over(&facts(game), now) {
            sky.carry_out(game, vec![Act::HandOver]);
            Arrival::TakesOver
        } else if sky.rule.has_arrived() {
            Arrival::Above
        } else {
            Arrival::Waits
        };
    }
    if sky.rule.runs() || sky.taken.has_the_camera() || script_camera::shown() {
        return Arrival::Above;
    }
    let acts = sky.rule.arrive(now);
    sky.carry_out(game, acts);
    let place = live::stands(game);
    sky.to = place.filter(|_| stands);
    if sky.to.is_some() {
        sky.rule.aim();
        sky.rule.land(now);
    }
    drop(sky);
    script_camera::forget();
    if let Some((from, _)) = place {
        tracing::info!("sky: the camera goes up under the game's loading screen");
        live::pull_out(game, from);
    }
    Arrival::Waits
}

/// The loading screen goes: the camera comes down, with the framework's pages back once it is there, or
/// it waits for a spawn that is held.
pub(crate) fn show(game: &Game) {
    let mut sky = sky();
    if sky.rule.is_arriving() {
        crate::platform::join::set_covered(true);
        let acts = sky.rule.show(Instant::now());
        sky.carry_out(game, acts);
    }
}
