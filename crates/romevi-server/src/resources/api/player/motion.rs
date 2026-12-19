// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `playerMotion` and `playerTimeOnline`, for `player:GetHeading`, `GetVelocity`, `GetSpeed`
//! and `GetTimeOnline`: what the server's world holds of a player, read without sending anything.
use romevi_script::mlua;
use romevi_session::PlayerId;
use std::sync::Weak;

/// The player a script's number names; none for 0 or a number that is no id.
fn player(id: i64) -> Option<PlayerId> {
    u64::try_from(id)
        .ok()
        .filter(|id| *id != 0)
        .map(PlayerId::new)
}

/// Add the primitives of this file to `primitives`; nothing without a world (the tests' hosts).
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let hub = world.clone();
    primitives.set(
        "playerMotion",
        lua.create_function(move |_, id: i64| {
            let motion = player(id)
                .zip(hub.upgrade())
                .and_then(|(player, shared)| shared.player_heading_and_velocity(player));
            // heading, x, y, z: four nils before the player has a pose.
            let (heading, velocity) = motion.unzip();
            let axis = |index: usize| velocity.map(|velocity: [f32; 3]| velocity[index]);
            Ok((heading, axis(0), axis(1), axis(2)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "playerTimeOnline",
        lua.create_function(move |_, id: i64| {
            let now = std::time::Instant::now();
            let online = player(id)
                .zip(hub.upgrade())
                .and_then(|(player, shared)| shared.player_time_online(player, now));
            Ok(online.map(|took| took.as_secs()))
        })?,
    )?;
    Ok(())
}
