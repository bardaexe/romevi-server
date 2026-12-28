// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The way from one world to the next, over the sky: the game's own switch camera pulls out from the
//! player, the game's own loading screen is up for as long as the work takes, and the camera comes down
//! where the player stands then. For a join from single player, a switch between servers, and (the first
//! half of it) a leave, after which the game starts anew. [`rule`] says when; here it is done, once a
//! frame ([`tick`]).
//!
//! Both are the game's (`docs/design/NATIVES-TRACED.md`, "The character switch's camera" and "Blips,
//! fades and passing through"). The camera is started without a place to go down to, so that it waits in
//! the sky; the loading screen comes with a fade out that asks for it. Should the loading screen not
//! come, the framework's plain cover stands in for it, with a line in the log.

mod live;
mod rule;
#[cfg(test)]
mod rule_tests;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::game::Game;
use crate::game::natives::script_camera;

use live::{act, facts};
use rule::{Act, Rule};

/// The way, and where it goes down.
struct Sky {
    rule: Rule,
    to: Option<([f32; 3], f32)>,
    /// The player stands there.
    placed: bool,
}

static SKY: Mutex<Sky> = Mutex::new(Sky {
    rule: Rule::new(),
    to: None,
    placed: false,
});

fn sky() -> MutexGuard<'static, Sky> {
    SKY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The camera pulls out from the player, then the loading screen goes up. `short`: the game ends soon.
pub(crate) fn rise(game: &Game, short: bool) {
    let mut sky = sky();
    if !sky.rule.rise(short, Instant::now()) {
        return;
    }
    (sky.to, sky.placed) = (None, false);
    drop(sky);
    script_camera::forget();
    if let Some((from, _)) = live::stands(game) {
        tracing::info!("sky: the camera pulls out");
        live::pull_out(game, from);
    }
}

/// The player is put at `to`, with this heading in radians: there the camera comes down.
pub(crate) fn aim(to: [f32; 3], heading: f32) {
    let mut sky = sky();
    if sky.rule.runs() {
        (sky.to, sky.placed) = (Some((to, heading)), false);
        sky.rule.aim();
    }
}

/// The player stands where they are to be seen: the camera comes down.
fn land() {
    sky().rule.land(Instant::now());
}

/// The server's spawn or teleport has landed: over a held spawn the camera comes down now, under the
/// loading screen once that goes.
pub(crate) fn landed() {
    let mut sky = sky();
    sky.placed = true;
    if sky.rule.is_open() {
        sky.rule.land(Instant::now());
    }
}

/// The camera comes down onto the player where they stand now, unless it was told of a place already.
pub(crate) fn land_here(game: &Game) {
    let known = sky().to.is_some();
    if !known && let Some((at, heading)) = live::stands(game) {
        aim(at, heading);
    }
    land();
}

/// A resource of the server holds the spawn, and its page is to be seen: the loading screen goes and the
/// camera waits in the sky, or comes down when the resource had the player put somewhere. False when the
/// screen is not up.
pub(crate) fn open(game: &Game) -> bool {
    if sky().placed {
        land();
        return true;
    }
    let opened = sky().rule.open(Instant::now());
    if opened {
        tracing::info!("sky: the loading screen goes; the camera waits for the spawn");
        act(game, Act::Lower, None);
        act(game, Act::Show, None);
    }
    opened
}

/// Whether the way is under way at all.
pub(crate) fn runs() -> bool {
    sky().rule.runs()
}

/// Whether the world is hidden behind the loading screen.
pub(crate) fn covers(game: &Game) -> bool {
    let sky = sky();
    sky.rule.runs() && sky.rule.covers(&facts(game))
}

/// A resource shows a camera of its own, or put the player somewhere by itself, while the camera waits in
/// the sky: ours goes.
pub(crate) fn give_way(game: &Game) {
    let mut sky = sky();
    if sky.rule.is_open() {
        tracing::info!("sky: the camera gives way to the server's");
        let acts = sky.rule.cut();
        drop(sky);
        acts.into_iter().for_each(|what| act(game, what, None));
    }
}

/// Once a frame, inside the framework's script thread, whatever else runs.
pub(crate) fn tick(game: &Game) {
    let mut sky = sky();
    if !sky.rule.runs() {
        return;
    }
    if sky.rule.is_open() && script_camera::shown() {
        drop(sky);
        return give_way(game);
    }
    let to = sky.to;
    let acts = sky.rule.step(&facts(game), Instant::now());
    drop(sky);
    for what in acts {
        tracing::info!("sky: {what:?}");
        act(game, what, to);
    }
}
