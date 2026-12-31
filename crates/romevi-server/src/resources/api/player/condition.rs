// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `playerCondition` and `setPlayerCondition`, for `player:SetInvincible`, `IsInvincible`,
//! `SetFrozen` and `IsFrozen`: one value per player in their seat (the world's
//! `set_player_condition`), the last call wins whichever resource made it. Their game is ordered
//! (`Order::Condition`) when it changes and again when its push stream opens.
//!
//! `playerCuffed` and `setPlayerCuffed`, for `player:SetCuffed` and `IsCuffed`: this resource's
//! ask (the world's `set_player_cuffed`); the player is cuffed while any resource asks, and the
//! asks of a resource that stops go.
use romevi_script::mlua;
use romevi_session::PlayerId;
use romevi_session::entity::player_flag;
use std::sync::Weak;

/// The bit a script's word names: `'invincible'` or `'frozen'`.
fn bit(word: &str) -> Option<u8> {
    match word {
        "invincible" => Some(player_flag::INVINCIBLE),
        "frozen" => Some(player_flag::FROZEN),
        _ => None,
    }
}

/// The player a script's number names; none for 0 or a number that is no id.
fn player(id: i64) -> Option<PlayerId> {
    u64::try_from(id)
        .ok()
        .filter(|id| *id != 0)
        .map(PlayerId::new)
}

/// Add the primitives of this file to `primitives`; nothing without a world (the tests' hosts).
pub(super) fn primitives(
    resource: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let hub = world.clone();
    primitives.set(
        "playerCondition",
        lua.create_function(move |_, (id, word): (i64, String)| {
            let (Some(id), Some(bit), Some(shared)) = (player(id), bit(&word), hub.upgrade())
            else {
                return Ok(false);
            };
            Ok(shared.world(|world| world.player_condition(id)) & bit != 0)
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "setPlayerCondition",
        lua.create_function(move |_, (id, word, on): (i64, String, bool)| {
            let Some(bit) = bit(&word) else {
                return Err(mlua::Error::runtime(format!("no condition named {word}")));
            };
            let gone = (false, Some("gone"));
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(gone);
            };
            Ok(
                match shared.decide(|world| world.set_player_condition(id, bit, on)) {
                    Ok(()) => (true, None),
                    Err(_) => gone,
                },
            )
        })?,
    )?;
    cuffs(resource, lua, primitives, world)
}

/// The cuff primitives: `P.setPlayerCuffed(id, on)` -> `true` or `false, 'gone'`, and
/// `P.playerCuffed(id)`.
fn cuffs(
    resource: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: &Weak<crate::app::Hub>,
) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "playerCuffed",
        lua.create_function(move |_, id: i64| {
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(false);
            };
            Ok(shared.world(|world| world.player_cuffed(id)))
        })?,
    )?;
    let (hub, resource) = (world.clone(), resource.to_owned());
    primitives.set(
        "setPlayerCuffed",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let gone = (false, Some("gone"));
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(gone);
            };
            Ok(
                match shared.decide(|world| world.set_player_cuffed(id, &resource, on)) {
                    Ok(()) => (true, None),
                    Err(_) => gone,
                },
            )
        })?,
    )?;
    Ok(())
}
