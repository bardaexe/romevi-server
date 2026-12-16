// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The online features, run once per frame inside the framework's script scope.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use crate::natives::Game;
use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::story::{self, Isolation};

use crate::session::Session;

/// The session starts with the first tick: the player is in the world by then.
static SESSION: OnceLock<Session> = OnceLock::new();

/// Free roam: where ending the game's story is, and whether it can no longer be done.
struct FreeRoam {
    isolation: Isolation,
    isolated: bool,
    failed: bool,
}

static FREE_ROAM: Mutex<FreeRoam> = Mutex::new(FreeRoam {
    isolation: Isolation::new(),
    isolated: false,
    failed: false,
});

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
    let reading = crate::local::read(&game);
    crate::prompts::ride(
        &game,
        reading.as_ref().and_then(|reading| reading.ride.as_ref()),
    );
    session.publish(reading.as_ref().and_then(crate::local::transform));
    free_roam(image, verified, owner, session);
    // SAFETY: as above.
    unsafe { crate::world::tick(image, session.in_world()) };
    crate::world::environment(&game);
    crate::places::tick(&game, session.in_world());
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
    let population = crate::census::tick(&game, session.in_world(), reading.as_ref());
    // The streets first: what this game's population gave is adopted before copies are made.
    crate::streets::tick(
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
    crate::vehicles::tick(&game, me, session.in_world(), &vehicles, reading.as_ref());
    crate::peds::tick(&game, me, session.in_world(), &entities);
    crate::objects::tick(&game, me, session.in_world(), &entities, reading.as_ref());
    // The other players near this one, as stand-ins.
    let shown = guests() && session.in_world();
    let age = |player| session.sample_age(player);
    crate::others::tick(
        &game,
        shown,
        &session.others(),
        &crate::others::Seen {
            population: population.as_ref(),
            me: reading.as_ref().map(|reading| reading.position),
            age: &age,
            now: Instant::now(),
        },
    );
    crate::indoors::tick(&game, session.in_world(), reading.as_ref());
    // Resources' interactions, menus and notices.
    crate::ui::tick(&game, me.is_some(), session.in_world(), reading.as_ref());
    // The local player's shots and hits, and the server's fight orders: health, deaths.
    // SAFETY: as above.
    unsafe { crate::hits::tick(image, reading.as_ref(), me) };
    // The orders' damage, explosions and fires go through the game hooks' policy.
    romevi_game::hooks::ordered(|| {
        crate::fight::tick(&game, me);
        crate::blasts::tick(&game, me);
    });
    crate::telemetry::frame(session, reading.as_ref());
}

/// Whether other players are drawn (`ROMEVI_COOP_GUEST_ACTORS`, on unless `0`).
fn guests() -> bool {
    static GUESTS: OnceLock<bool> = OnceLock::new();
    *GUESTS.get_or_init(|| std::env::var("ROMEVI_COOP_GUEST_ACTORS").map_or(true, |v| v != "0"))
}

/// End the game's story and keep it ended; tell the session when it is.
fn free_roam(image: &Image, verified: Verified, owner: u32, session: &Session) {
    let Ok(mut state) = FREE_ROAM.lock() else {
        return;
    };
    if state.failed {
        return;
    }
    // SAFETY: called from `Owner::tick`, inside the owner's scope on the game's main thread.
    match unsafe { story::tick(image, verified, owner, &mut state.isolation, Instant::now()) } {
        Ok(pass) => {
            for hash in &pass.asked {
                tracing::info!("free roam: script {hash:08X} asked to exit");
            }
            for hash in &pass.left {
                tracing::info!("free roam: script {hash:08X} left when asked");
            }
            for hash in &pass.ended {
                tracing::warn!("free roam: script {hash:08X} did not leave when asked; ended");
            }
            for hash in &pass.unasked {
                tracing::warn!(
                    "free roam: script {hash:08X} could not be asked to exit; ended at once"
                );
            }
            probe_log();
            for hash in romevi_game::hooks::starts::refused() {
                tracing::info!(
                    "free roam: start of script {hash:08X} refused ({} refused so far)",
                    romevi_game::hooks::starts::refused_count()
                );
            }
            if pass.isolated != state.isolated {
                state.isolated = pass.isolated;
                if pass.isolated {
                    tracing::info!("free roam: the game's story is ended");
                } else {
                    tracing::info!("free roam: a game script came back; ending it");
                }
                session.free_roam(pass.isolated);
            }
        }
        Err(error) => {
            tracing::error!("free roam is not possible: {error}");
            state.failed = true;
            session.free_roam_failed(
                "This game build cannot leave the story for free roam, so it cannot play online."
                    .into(),
            );
        }
    }
}

/// The development probe's lines (`romevi_game::probe`; nothing unless it is on): each start
/// asked in free roam, and the save requests when their count changes.
fn probe_log() {
    static SAVES: Mutex<(u64, u64)> = Mutex::new((0, 0));
    let (starts, dropped) = romevi_game::probe::starts();
    for start in starts {
        tracing::info!(
            "world probe: start of script {:08X} {}{}",
            start.hash,
            if start.allowed { "allowed" } else { "refused" },
            if dropped > 0 {
                format!(" ({dropped} not logged so far)")
            } else {
                String::new()
            }
        );
    }
    let now = romevi_game::probe::saves();
    if let Ok(mut seen) = SAVES.lock()
        && *seen != now
    {
        *seen = now;
        tracing::warn!(
            "world probe: save requests so far: {} autosave, {} script save",
            now.0,
            now.1
        );
    }
}

/// The running session, if the game got far enough to start one.
pub fn session() -> Option<&'static Session> {
    SESSION.get()
}
