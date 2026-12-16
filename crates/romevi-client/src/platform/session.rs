// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game's frame and the session thread share: the local player's pose, the other players
//! and entities near it, whether the game is in the server's world, and the session's status.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use romevi_session::packet::ToServer;
use romevi_session::remote::Remotes;
use romevi_session::{PlayerId, Snapshot, Transform};

/// Milliseconds since the client started: the clock interpolation runs on.
pub(crate) fn clock() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Connecting,
    Online {
        player: u64,
    },
    /// Not playing, and why, in words for the player.
    Offline(String),
}

#[derive(Default)]
pub(crate) struct State {
    pose: Option<Transform>,
    /// Who is on the server.
    pub(crate) roster: Option<Snapshot>,
    /// The players near this one, as the server's views gave them.
    pub(crate) remotes: Remotes,
    /// The server let this game into its world (it reported free roam there).
    in_world: bool,
    status: Option<Status>,
    /// The game's story is ended: the server may put the player in its world.
    free_roam: bool,
    /// Free roam cannot be reached in this game, and why.
    free_roam_failed: Option<String>,
    /// The game is ending itself: what to tell the server before leaving.
    ending: Option<ToServer>,
}

/// What the game tick and the session thread share.
#[derive(Clone, Default)]
pub struct Session {
    pub(crate) state: Arc<Mutex<State>>,
    pub(crate) stop: Arc<AtomicBool>,
}

impl Session {
    /// The local player's latest state, from the frame tick.
    pub fn publish(&self, pose: Option<Transform>) {
        if let Ok(mut state) = self.state.lock() {
            state.pose = pose;
        }
    }

    /// Whether the game's story is ended (the frame tick's free roam).
    pub fn free_roam(&self, isolated: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.free_roam = isolated;
        }
    }

    /// Free roam cannot be reached: leave the server with `reason`.
    pub fn free_roam_failed(&self, reason: String) {
        if let Ok(mut state) = self.state.lock() {
            state.free_roam_failed = Some(reason);
        }
    }

    /// The other players near this one, where they are shown now (interpolated).
    pub fn others(&self) -> Vec<(PlayerId, Transform)> {
        self.state
            .lock()
            .map(|state| state.remotes.poses(clock()))
            .unwrap_or_default()
    }

    /// The shared vehicles near this player, where they are shown now (interpolated), with the
    /// server's decisions as its newest view has them.
    pub(crate) fn entities(&self) -> Vec<romevi_session::entity::Shared> {
        self.state
            .lock()
            .map(|state| state.remotes.entities(clock()))
            .unwrap_or_default()
    }

    /// How old the newest sample of `player` is, in milliseconds (the stand-ins' check line).
    pub(crate) fn sample_age(&self, player: PlayerId) -> Option<f64> {
        self.state.lock().ok()?.remotes.age(player, clock())
    }

    /// The server's time (its milliseconds) of what is shown now: what a hit report names.
    pub fn shown_at(&self) -> Option<u32> {
        self.state.lock().ok()?.remotes.shown_at(clock())
    }

    /// Whether this game is in the server's world: others are shown only then.
    pub fn in_world(&self) -> bool {
        self.state.lock().is_ok_and(|state| state.in_world)
    }

    /// Who is on the server, as last read.
    pub fn roster(&self) -> Option<Snapshot> {
        self.state.lock().ok()?.roster.clone()
    }

    pub fn status(&self) -> Status {
        self.state
            .lock()
            .ok()
            .and_then(|s| s.status.clone())
            .unwrap_or(Status::Connecting)
    }

    /// Leave the server and give the lease back.
    pub fn leave(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// The game is ending itself: send the server `notice` (once, if the connection allows),
    /// then leave as [`Session::leave`] does. The session goes offline with the notice's
    /// reason.
    pub fn end(&self, notice: ToServer) {
        if let Ok(mut state) = self.state.lock() {
            state.ending = Some(notice);
        }
        self.stop.store(true, Ordering::Relaxed);
    }

    pub(crate) fn take_ending(&self) -> Option<ToServer> {
        self.state.lock().ok()?.ending.take()
    }

    pub(crate) fn set_status(&self, status: Status) {
        if let Ok(mut state) = self.state.lock() {
            state.status = Some(status);
        }
    }

    pub(crate) fn pose(&self) -> Option<Transform> {
        self.state.lock().ok().and_then(|s| s.pose)
    }

    pub(crate) fn set_in_world(&self, in_world: bool) {
        if let Ok(mut state) = self.state.lock() {
            state.in_world = in_world;
            if !in_world {
                state.remotes.clear();
            }
        }
    }

    /// Whether the story is ended, or why it never will be.
    pub(crate) fn story(&self) -> Result<bool, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "The session stopped.".to_string())?;
        match &state.free_roam_failed {
            Some(reason) => Err(reason.clone()),
            None => Ok(state.free_roam),
        }
    }
}

/// The session starts with the first tick: the player is in the world by then.
pub(crate) static SESSION: OnceLock<Session> = OnceLock::new();

/// The running session, if the game got far enough to start one.
pub fn session() -> Option<&'static Session> {
    SESSION.get()
}
