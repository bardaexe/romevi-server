// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The frame driver's tick: starts the framework's script thread, then runs the frame inside it.

use std::sync::{Mutex, PoisonError};

use romevi_game::image::Image;
use romevi_game::natives::Verified;
use romevi_game::player;
use romevi_game::script::{self, Owner};

pub(super) struct Tick {
    pub(super) verified: Verified,
    pub(super) owner: Option<Owner>,
    /// The owner could not be started for a reason that will not change this session.
    pub(super) failed: bool,
    /// When the wait for the owner was last logged, and how many frames it has lasted.
    pub(super) waited: Option<std::time::Instant>,
    pub(super) frames: u64,
}

/// How often a wait for the framework's script thread is logged.
const WAITING_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

impl Tick {
    /// The framework's script thread cannot start yet: say what it waits for, now and then,
    /// with the game scripts that are running, so a wait that never ends shows in the log.
    fn waiting(&mut self, image: &Image, what: &str) {
        self.frames += 1;
        let now = std::time::Instant::now();
        if self.waited.is_some_and(|at| now - at < WAITING_EVERY) {
            return;
        }
        self.waited = Some(now);
        let running: Vec<String> = script::threads(image)
            .iter()
            .map(|t| format!("{:#010x}/{}", t.hash, t.state))
            .collect();
        tracing::info!(
            "framework script thread: waiting for {what} ({} frames so far); game scripts \
             running (hash/state), {}: {}; looking for {:#010x} in state 2",
            self.frames,
            running.len(),
            running.join(" "),
            script::HOST_SCRIPT_HASH,
        );
        if running.is_empty() {
            tracing::info!(
                "framework script thread: the game's thread list as read: {}",
                script::list_report(image)
            );
        }
    }
}

pub(super) static TICK: Mutex<Option<Tick>> = Mutex::new(None);

/// Once per frame, after the game's script scheduler: on whichever of the game's worker threads
/// ran it this frame. `TICK`'s lock keeps two ticks from ever overlapping.
pub(super) fn tick() {
    let Some(image) = Image::get() else { return };
    // The key prompts' situation: the game's menus and map.
    crate::prompts::ui(image.native_ui());
    // A tick that panicked holding the lock left it poisoned: the state is still the frame's,
    // and the next tick goes on with it (the frame driver ends the session if ticks keep
    // failing).
    let mut guard = TICK.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(state) = guard.as_mut() else { return };
    if state.failed {
        return;
    }
    let owner = match state.owner {
        Some(owner) => owner,
        // The game script the owner copies runs once the player is in the world.
        None if player::local(image).is_none() => {
            state.waiting(image, "the local player");
            return;
        }
        // SAFETY: the frame driver runs after the game's script scheduler, where the game's
        // own scripts run.
        None => match unsafe { Owner::start(image, state.verified) } {
            Ok(owner) => {
                tracing::info!("framework script thread {} started", owner.id);
                state.owner = Some(owner);
                owner
            }
            Err(script::Error::NotReady) => {
                state.waiting(image, "the game to report it is ready");
                return;
            }
            Err(script::Error::NoHost) => {
                state.waiting(image, "the game script the framework copies");
                return;
            }
            Err(error) => {
                tracing::error!(
                    "framework script thread refused: {error}; online features stay off"
                );
                state.failed = true;
                return;
            }
        },
    };
    // The story's holds on place categories, released in their holders' own scopes: entered
    // from here, outside the framework's.
    // SAFETY: as above; the owner has started.
    unsafe { crate::world::places::holds(image, owner.id) };
    // SAFETY: as above.
    let verified = state.verified;
    if let Err(error) = unsafe {
        owner.tick(image, || {
            // Before the first native: whether the lock reads true on this build.
            crate::game::natives::check_lock(image);
            crate::frame::tick(image, verified, owner.id)
        })
    } {
        tracing::error!("framework tick stopped: {error}");
        state.failed = true;
        return;
    }
    // SAFETY: as above, outside the owner's scope.
    unsafe { recycle(image, state, owner) };
}

/// A switch to another server asked for a fresh script thread: this one ends now, and the next
/// frame starts another.
///
/// # Safety
/// From the frame driver, after the game's script scheduler, outside the owner's scope.
unsafe fn recycle(image: &Image, state: &mut Tick, owner: Owner) {
    if !crate::platform::recycle::take() {
        return;
    }
    // SAFETY: the caller's promise.
    match unsafe { owner.end(image) } {
        Ok(()) => tracing::info!("framework script thread {} ended for a switch", owner.id),
        Err(error) => tracing::warn!(
            "framework script thread {} could not be ended for a switch: {error}",
            owner.id
        ),
    }
    state.owner = None;
}

/// The frame driver gave up on the tick: it panicked too often in a short while
/// (`romevi_game::script::tick_failures`). The player would stand in a world that no longer
/// moves while the server still counts them in, so the session ends: the server is told why, the
/// launcher shows the player, and the game closes.
pub(super) fn stopped() {
    crate::platform::fatal::end(crate::platform::fatal::Ending {
        reason: format!(
            "the framework's frame failed {} times within {:?}; without it the game no longer \
             takes part in the server's world, so the game ends instead",
            romevi_game::script::tick_failures::FAILURE_LIMIT,
            romevi_game::script::tick_failures::FAILURE_WINDOW,
        ),
        shown: "The game closed: ROME VI's part of the game kept failing, so you could no \
                longer play on the server. Please send a problem report; framework.log has the \
                details."
            .to_owned(),
        resource: crate::game::natives::FRAMEWORK.to_owned(),
        native: String::new(),
    })
}
