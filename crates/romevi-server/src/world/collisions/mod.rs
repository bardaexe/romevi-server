// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which players pass through each other: the rules behind `player:SetCollidesWith` and
//! `player:SetCollidesWithPlayers`.
//!
//! - **What resources hold.** A resource makes two players pass through each other (a pair), or
//!   makes one player pass through every other player. Each hold is per resource: two resources
//!   never undo each other, and a hold goes when its resource lets go or stops, and with the
//!   player when they leave. Two players pass through each other while any resource holds their
//!   pair, or holds either of them against everyone.
//! - **What each game is told.** A game applies only what touches its own player, so each is
//!   sent its own answer (`order::PassThrough`: every other player, or a list): when its player
//!   is spawned, and whenever it changes. The game keeps each pair apart within its own limit
//!   (`romevi-client`'s `world/others/pass_through.rs`).
//!
//! Pure rules: no clock, no sending; the script host keeps them and queues what they return
//! (`resources::api::player`).

mod rules;
#[cfg(test)]
mod tests;

pub(crate) use rules::{Collisions, Refused};
