// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `playerAim` and `playerAimTarget`, for `player:IsAiming`, `GetAimPosition` and
//! `GetAimTarget`: what the server keeps of the player's last sample, and the shared thing their
//! game said they aim at (`crate::world::fights::aim`).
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
        "playerAim",
        lua.create_function(move |lua, id: i64| {
            let read = player(id)
                .zip(hub.upgrade())
                .map(|(id, shared)| shared.world(|world| world.aim_point(id)));
            let (aiming, point) = read.unwrap_or((false, None));
            match point {
                Some([x, y, z]) => mlua::IntoLuaMulti::into_lua_multi((aiming, x, y, z), lua),
                None => mlua::IntoLuaMulti::into_lua_multi(aiming, lua),
            }
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "playerAimTarget",
        lua.create_function(move |_, id: i64| {
            Ok(player(id)
                .zip(hub.upgrade())
                .and_then(|(id, shared)| shared.world(|world| world.aim_target(id))))
        })?,
    )?;
    Ok(())
}
