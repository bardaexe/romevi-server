// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources read of a player's motion and time on the server: the world's rules read
//! under its lock, for `player:GetHeading`, `GetVelocity`, `GetSpeed` and `GetTimeOnline`.
use crate::app::Hub;
use romevi_session::PlayerId;
use std::time::{Duration, Instant};

impl Hub {
    /// Which way `player` faces (degrees) and their velocity (metres a second), by their last
    /// accepted pose; None before they have one.
    pub(crate) fn player_heading_and_velocity(&self, player: PlayerId) -> Option<(f32, [f32; 3])> {
        self.world(|lobby| lobby.heading_and_velocity(player))
    }

    /// How long `player`'s game has held its seat at `now`; None when no connection holds it.
    pub(crate) fn player_time_online(&self, player: PlayerId, now: Instant) -> Option<Duration> {
        self.world(|lobby| lobby.time_online(player, now))
    }
}
