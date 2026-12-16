// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Free roam: the game's story is ended, and kept ended, once a frame.

use std::sync::Mutex;
use std::time::Instant;

use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::story::{self, Isolation};

use crate::platform::session::Session;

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

/// End the game's story and keep it ended; tell the session when it is.
pub(super) fn free_roam(image: &Image, verified: Verified, owner: u32, session: &Session) {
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
