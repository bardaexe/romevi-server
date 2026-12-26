// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's health and armour as a resource sets them: asked of the world
//! (`crate::world::fights::Standing`), which refuses for a player who is gone or dead.
use std::time::Instant;

/// `setPlayerHealth` carried out: whether the health was set, or why not (`gone`, `dead`).
pub(super) fn set_health(
    shared: &crate::app::Hub,
    player: u64,
    health: f32,
) -> (bool, Option<&'static str>) {
    let player = romevi_session::PlayerId::new(player);
    let made = shared.decide(|world| world.set_player_health(player, health, Instant::now()));
    refused_as(made)
}

/// `setPlayerArmour` carried out: whether the armour was set, or why not (`gone`, `dead`).
pub(super) fn set_armour(
    shared: &crate::app::Hub,
    player: u64,
    armour: f32,
) -> (bool, Option<&'static str>) {
    let player = romevi_session::PlayerId::new(player);
    refused_as(shared.decide(|world| world.set_player_armour(player, armour)))
}

/// A world's answer to a resource's health or armour, as the script hears it.
fn refused_as(made: Result<(), &'static str>) -> (bool, Option<&'static str>) {
    match made {
        Ok(()) => (true, None),
        Err("no such player") => (false, Some("gone")),
        Err(_) => (false, Some("dead")),
    }
}
