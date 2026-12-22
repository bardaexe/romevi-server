// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The ammunition primitives of `Player` (`player:GiveAmmo`, `SetAmmo`, `GetAmmo`...) and its
//! hooks; the rules are the world's (`crate::world::ammo`).
use std::sync::Weak;

use romevi_script::{Runtime, mlua};
use romevi_session::PlayerId;
use romevi_session::resource::Event;
use serde_json::json;

use super::{hook, player_id};
use crate::app::Hub;
use crate::world::ammo::Gain;

/// `P.giveAmmo(id, weapon, by)`, `P.setAmmo(id, weapon, rounds)` (true, or false when the player
/// is not here), `P.expectLoad(id, weapon)`, `P.ammo(id, weapon)` and `P.allAmmo(id)` (`{ {type,
/// rounds}, ... }`). Only with the server's world.
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let of = |id: i64| PlayerId::new(player_id(id));
    let hub = world.clone();
    primitives.set(
        "giveAmmo",
        lua.create_function(move |_, (id, weapon, by): (i64, i64, i64)| {
            Ok(hub
                .upgrade()
                .is_some_and(|server| server.give_ammo(of(id), weapon as u32, by).is_ok()))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "setAmmo",
        lua.create_function(move |_, (id, weapon, rounds): (i64, i64, u32)| {
            Ok(hub
                .upgrade()
                .is_some_and(|server| server.set_ammo(of(id), weapon as u32, rounds).is_ok()))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "expectLoad",
        lua.create_function(move |_, (id, weapon): (i64, i64)| {
            if let Some(server) = hub.upgrade() {
                server.expect_load(of(id), weapon as u32);
            }
            Ok(())
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "ammo",
        lua.create_function(move |_, (id, weapon): (i64, i64)| {
            Ok(hub
                .upgrade()
                .and_then(|server| server.world(|world| world.ammo(of(id), weapon as u32))))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "allAmmo",
        lua.create_function(move |lua, id: i64| {
            let all = hub
                .upgrade()
                .map(|server| server.world(|world| world.all_ammo(of(id))))
                .unwrap_or_default();
            lua.create_sequence_from(all.into_iter().map(|(ammo, rounds)| [ammo, rounds]))
        })?,
    )
}

/// `Player.OnAmmoChanging` for `gain`: whether a handler agreed and none refused.
pub(in crate::resources) fn asked(runtime: &mut Runtime, gain: Gain) -> bool {
    let change = json!({
        "ammo": gain.ammo,
        "old": gain.old,
        "new": gain.old + gain.rounds,
        "cause": "gain",
    });
    let said = runtime.ask("Player.OnAmmoChanging", &[json!(gain.player.get()), change]);
    said.agreed && !said.refused
}

/// `Player.OnAmmoChanged` for `source`.
pub(super) fn changed(runtime: &mut Runtime, event: &Event, source: u64) {
    let change = event.args.first().cloned().unwrap_or_default();
    hook(runtime, "Player.OnAmmoChanged", &[json!(source), change]);
}

#[cfg(test)]
#[path = "ammo_tests.rs"]
mod tests;
