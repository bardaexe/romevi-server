// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The way from one world to the next, over the sky: the game's own switch camera pulls out from the
//! player, the game's own loading screen is up for as long as the work takes, and the camera comes down
//! where the player stands then. For a join from single player, a switch between servers, and (the first
//! half of it) a leave, after which the game starts anew; and its second half for a game that starts on a
//! server ([`arrive`]): there the loading screen the game started with goes over to the way's own, and the
//! camera goes up under it. [`rule`] says when; here it is done, once a
//! frame ([`tick`]).
//!
//! Both are the game's (`docs/design/NATIVES-TRACED.md`, "The character switch's camera" and "Blips,
//! fades and passing through"). The camera is started without a place to go down to, so that it waits in
//! the sky; the loading screen comes with a fade out that asks for it. Should the loading screen not
//! come, the framework's plain cover stands in for it, with a line in the log.
//!
//! Two more things stand beside it, each for itself, for the resources of the server
//! ([`crate::platform::sky`]): the loading screen one keeps up or ends ([`kept`]), and the camera one
//! holds ([`held`], which takes the picture over from the way's own and moves as it is told). A resource
//! that asks for neither changes nothing here. What one holds ends with the session, and with the next
//! way over the sky.

mod flight;
mod frame;
mod held;
#[cfg(test)]
mod held_tests;
mod kept;
mod lens;
mod live;
mod rule;
#[cfg(test)]
mod rule_tests;
mod taken;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use crate::game::Game;
use crate::game::natives::script_camera;

use live::facts;
use rule::{Act, Rule};
use taken::Taken;

pub(crate) use frame::tick;
pub(crate) use held::Body;

/// The way, and where it goes down.
struct Sky {
    rule: Rule,
    to: Option<([f32; 3], f32)>,
    /// The player stands where the server last put them.
    placed: bool,
    /// They are on their way there.
    travels: bool,
    /// What the server's resources hold of it.
    taken: Taken,
}

static SKY: Mutex<Sky> = Mutex::new(Sky {
    rule: Rule::new(),
    to: None,
    placed: false,
    travels: false,
    taken: Taken::new(),
});

fn sky() -> MutexGuard<'static, Sky> {
    SKY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The camera pulls out from the player, then the loading screen goes up. `short`: the game ends soon.
pub(crate) fn rise(game: &Game, short: bool) {
    let mut sky = sky();
    let covered = sky.rule.wants_the_screen();
    sky.taken.give_back(game, covered);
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

/// The player is put at `to`, with this heading in radians: there the camera comes down.
pub(crate) fn aim(to: [f32; 3], heading: f32) {
    let mut sky = sky();
    (sky.placed, sky.travels) = (false, true);
    if sky.rule.runs() {
        sky.to = Some((to, heading));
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
    (sky.placed, sky.travels) = (true, false);
    if sky.rule.is_open() || sky.rule.is_arriving() {
        sky.rule.land(Instant::now());
    }
}

/// The camera comes down onto the player where they stand now, unless it was told of a place already.
pub(crate) fn land_here(game: &Game) {
    let known = sky().to.is_some();
    if !known && let Some((at, heading)) = live::stands(game) {
        let mut sky = sky();
        if sky.rule.runs() {
            sky.to = Some((at, heading));
            sky.rule.aim();
        }
    }
    land();
}

/// A resource of the server holds the spawn, and its page is to be seen, or one ended the loading
/// screen: it goes and the camera waits in the sky, or comes down when the player was put somewhere.
/// False when the screen is not up.
pub(crate) fn open(game: &Game) -> bool {
    if sky().placed {
        land();
        return true;
    }
    let mut sky = sky();
    let opened = sky.rule.open(Instant::now());
    if opened {
        tracing::info!("sky: the loading screen goes; the camera waits for the spawn");
        sky.act(game, Act::Lower);
        sky.act(game, Act::Show);
    }
    opened
}

/// Whether the way is under way at all.
pub(crate) fn runs() -> bool {
    sky().rule.runs()
}

/// Whether a spawn arrives under the way, or under what a resource holds: without a fade of its own.
pub(crate) fn takes_the_arrival() -> bool {
    let sky = sky();
    sky.rule.runs() || !sky.taken.is_idle()
}

/// The way there ended before the player landed: they stand where they are.
pub(crate) fn stopped() {
    sky().travels = false;
}

/// Whether the world is hidden behind the loading screen.
pub(crate) fn covers(game: &Game) -> bool {
    let sky = sky();
    sky.rule.runs() && sky.rule.covers(&facts(game))
}

/// A resource shows a camera of its own, or put the player somewhere by itself, while the camera waits in
/// the sky: ours goes.
pub(crate) fn give_way(game: &Game) {
    sky().give_way(game);
}

/// Whether the player's story is ended and they are on a server (`ready`): a resource's camera may have
/// the picture.
pub(crate) fn may_be_held(ready: bool) {
    sky().taken.allowed = ready;
}

/// How the world has the player's body for the camera a resource holds.
pub(crate) fn body() -> Body {
    sky().taken.held.body()
}

/// Whether a resource's camera is in use: where the player is, is not said meanwhile.
pub(crate) fn is_held() -> bool {
    sky().taken.held.runs()
}

/// Whether the picture is a camera's over the sky, the way's or a resource's, or on its way there or back.
pub(crate) fn is_above() -> bool {
    let sky = sky();
    sky.rule.runs() || sky.taken.held.runs()
}

/// Leaving the server: what its resources held goes back.
pub(crate) fn leave(game: &Game) {
    let mut sky = sky();
    let covered = sky.rule.wants_the_screen();
    sky.taken.give_back(game, covered);
}

/// Whether a resource of a server still holds something of it.
pub(crate) fn holds() -> bool {
    !sky().taken.is_idle()
}
