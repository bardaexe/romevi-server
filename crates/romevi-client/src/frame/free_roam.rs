// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Free roam: the game's story is ended, and kept ended, once a frame.

use std::sync::Mutex;
use std::time::Instant;

use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::story::{self, Isolation};

use crate::game::Game;
use crate::platform::session::Session;

use super::player_group::keep_player_group;
use super::probe::probe_log;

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

/// End the game's story and keep it ended, telling the session when it is; in free roam, keep
/// the local player in the `PLAYER` group ([`super::player_group`]). Whether the story is
/// isolated after this frame.
pub(super) fn free_roam(game: &Game, verified: Verified, owner: u32, session: &Session) -> bool {
    let roaming = end_story(game.image(), verified, owner, session);
    keep_player_group(game, roaming, Instant::now());
    super::event_probe::watch(game, Instant::now());
    super::gas_probe::watch(game, Instant::now());
    roaming
}

/// End the game's story and keep it ended; tell the session when it is. Whether the game is in
/// free roam (its story ended) after this frame's pass.
fn end_story(image: &Image, verified: Verified, owner: u32, session: &Session) -> bool {
    let Ok(mut state) = FREE_ROAM.lock() else {
        return false;
    };
    if state.failed {
        return false;
    }
    // The story ends half a second after the game asked to take its loading screen down.
    let world_up_since = super::join_hold::world_up_since();
    let isolation = &mut state.isolation;
    // SAFETY: called from `Owner::tick`, inside the owner's scope on the game's main thread.
    match unsafe {
        story::tick(
            image,
            verified,
            owner,
            isolation,
            world_up_since,
            Instant::now(),
        )
    } {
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
            probe_log(image);
            for hash in romevi_game::hooks::starts::refused() {
                tracing::info!(
                    "free roam: start of script {hash:08X} refused ({} refused so far)",
                    romevi_game::hooks::starts::refused_count()
                );
            }
            for told in romevi_game::hooks::starts::told() {
                tracing::warn!("{told}");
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
            state.isolated
        }
        Err(error) => {
            tracing::error!("free roam is not possible: {error}");
            state.failed = true;
            session.free_roam_failed(
                "This game build cannot leave the story for free roam, so it cannot play online."
                    .into(),
            );
            false
        }
    }
}
