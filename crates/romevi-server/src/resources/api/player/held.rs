// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `playerHeldWeapon`, for `player:GetHeldWeapon`, and `Player.OnHeldWeaponChanged`: the weapon
//! in a player's hand as their game reported it (`crate::world::fights::held`).
pub(super) use crate::world::fights::held::PLAYER_HELD_WEAPON_CHANGED;
use romevi_script::mlua;
use romevi_session::PlayerId;
use romevi_session::resource::Event;
use std::sync::Weak;

/// Add the primitive of this file to `primitives`; nothing without a world (the tests' hosts).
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
        "playerHeldWeapon",
        lua.create_function(move |_, id: i64| {
            let player = u64::try_from(id).ok().filter(|id| *id != 0);
            Ok(player.zip(hub.upgrade()).and_then(|(id, shared)| {
                shared.world(|world| world.held_weapon(PlayerId::new(id)))
            }))
        })?,
    )?;
    Ok(())
}

/// A change of the weapon in a player's hand, as `Player.OnHeldWeaponChanged`.
pub(super) fn fire(runtime: &mut romevi_script::Runtime, event: &Event) {
    super::hook(runtime, "Player.OnHeldWeaponChanged", &event.args);
}
