// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The online features, run once per frame inside the framework's script scope.

use std::sync::OnceLock;
use std::time::Instant;

use crate::game::Game;
use romevi_game::image::Image;
use romevi_game::natives::Verified;

use crate::platform::settings;
use crate::session::Session;

use super::free_roam::free_roam;

/// The session starts with the first tick: the player is in the world by then.
static SESSION: OnceLock<Session> = OnceLock::new();

/// Run every feature's per-frame step. `owner` is the framework's script thread, whose scope this
/// runs in.
pub fn tick(image: &Image, verified: Verified, owner: u32) {
    let session = SESSION.get_or_init(Session::start);
    // Not on the server (the join failed, or the server or the launcher was lost): the game
    // closes rather than going on alone, and the launcher says why.
    if let crate::session::Status::Offline(reason) = session.status() {
        crate::platform::fatal::offline(&reason);
    }
    // Still not back on the server well after the reconnect window, with the session thread held
    // up by a try: the game closes all the same.
    if crate::reconnect::overdue(Instant::now()) {
        crate::platform::fatal::offline(crate::reconnect::LOST);
    }
    // SAFETY: called from `Owner::tick`, inside the owner's scope on the game's main thread;
    // `game` is dropped before this returns.
    let game = unsafe { Game::new(image) };
    let reading = crate::game::local::read(&game);
    crate::prompts::ride(
        &game,
        reading.as_ref().and_then(|reading| reading.ride.as_ref()),
    );
    session.publish(reading.as_ref().and_then(crate::game::local::transform));
    free_roam(image, verified, owner, session);
    // SAFETY: as above.
    unsafe { crate::world::tick(image, session.in_world()) };
    crate::world::environment(&game);
    crate::world::places::tick(&game, session.in_world());
    // SAFETY: as above.
    unsafe { crate::natives::tick(image) };
    // SAFETY: as above.
    unsafe { crate::scripts::tick(image) };
    let me = match session.status() {
        crate::session::Status::Online { player } => Some(romevi_session::PlayerId::new(player)),
        _ => None,
    };
    // The shared entities near this player: vehicles (copies, what this game simulates,
    // seats), then peds (which sit in the vehicles' copies) and objects.
    let entities = session.entities();
    // The game's own population, read from its pools.
    let population = crate::game::census::tick(&game, session.in_world(), reading.as_ref());
    // The streets first: what this game's population gave is adopted before copies are made.
    crate::world::streets::tick(
        &game,
        me,
        session.in_world(),
        &entities,
        reading.as_ref(),
        population.as_ref(),
    );
    let vehicles: Vec<_> = entities
        .iter()
        .filter(|e| e.kind == romevi_session::entity::Kind::Vehicle)
        .cloned()
        .collect();
    crate::world::vehicles::tick(&game, me, session.in_world(), &vehicles, reading.as_ref());
    crate::world::peds::tick(&game, me, session.in_world(), &entities);
    crate::world::objects::tick(&game, me, session.in_world(), &entities, reading.as_ref());
    // The other players near this one, as stand-ins.
    let shown = settings::guests() && session.in_world();
    let age = |player| session.sample_age(player);
    crate::world::others::tick(
        &game,
        shown,
        &session.others(),
        &crate::world::others::Seen {
            population: population.as_ref(),
            me: reading.as_ref().map(|reading| reading.position),
            age: &age,
            now: Instant::now(),
        },
    );
    crate::world::indoors::tick(&game, session.in_world(), reading.as_ref());
    // Resources' interactions, menus and notices.
    crate::ui::tick(&game, me.is_some(), session.in_world(), reading.as_ref());
    // The local player's shots and hits, and the server's fight orders: health, deaths.
    // SAFETY: as above.
    unsafe { crate::combat::hits::tick(image, reading.as_ref(), me) };
    // The orders' damage, explosions and fires go through the game hooks' policy.
    romevi_game::hooks::ordered(|| {
        crate::combat::fight::tick(&game, me);
        crate::combat::blasts::tick(&game, me);
    });
    crate::telemetry::frame(session, reading.as_ref());
}

/// The running session, if the game got far enough to start one.
pub fn session() -> Option<&'static Session> {
    SESSION.get()
}
