// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game-system primitives of `Player` (`player:SetGameSystem`, `IsGameSystemEnabled`,
//! `GetGameSystems`): this resource's rule for a place type or a game system in one player's
//! game, laid over their bucket's rules and the owner's switches
//! (`crate::app::Hub::set_game_system`). Only with the server's world.
//!
//! - `P.setGameSystem(id, name, on)`: `true`; `false, 'gone'`; or `false, 'unknown', closest`
//!   when `name` is no place type and no game system. `on` nil takes this resource's rule back.
//! - `P.gameSystem(id, name)`: what the player's game is told, or `nil, closest` for an unknown
//!   name. A player who is not here reads the owner's switches.
//! - `P.gameSystems(id)`: every place type and game system with its switch, as above.
use crate::app::Hub;
use crate::world::features::rules::Scope;
use crate::world::rules::systems::Refused;
use romevi_script::mlua;
use romevi_session::PlayerId;
use std::sync::Weak;

/// What `P.setGameSystem` gives a script for a refusal.
const GONE: &str = "gone";
const UNKNOWN: &str = "unknown";

/// The player of a script's id; none for 0 or a negative number.
fn player(value: i64) -> Option<PlayerId> {
    u64::try_from(value)
        .ok()
        .filter(|id| *id != 0)
        .map(PlayerId::new)
}

/// What player `id`'s game is told (the owner's when there is no such player).
fn told(hub: &Hub, id: i64) -> crate::world::features::Features {
    match player(id) {
        Some(id) => hub.features_for(id),
        None => hub.features(),
    }
}

pub(super) fn systems(
    resource: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let (hub, resource) = (world.clone(), resource.to_owned());
    primitives.set(
        "setGameSystem",
        lua.create_function(move |_, (id, name, on): (i64, String, Option<bool>)| {
            let (Some(id), Some(shared)) = (player(id), hub.upgrade()) else {
                return Ok((false, Some(GONE), None));
            };
            Ok(
                match shared.set_game_system(&resource, Scope::Player(id), &name, on) {
                    Ok(()) => (true, None, None),
                    Err(Refused::Gone) => (false, Some(GONE), None),
                    Err(Refused::Unknown { closest }) => (false, Some(UNKNOWN), Some(closest)),
                },
            )
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "gameSystem",
        lua.create_function(move |_, (id, name): (i64, String)| {
            let Some(shared) = hub.upgrade() else {
                return Ok((None, None));
            };
            Ok(match told(&shared, id).switch(&name) {
                Some(on) => (Some(on), None),
                None => (
                    None,
                    Some(crate::world::features::closest_overridable(&name)),
                ),
            })
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "gameSystems",
        lua.create_function(move |lua, id: i64| {
            let table = lua.create_table()?;
            if let Some(shared) = hub.upgrade() {
                for (name, on) in told(&shared, id).switches() {
                    table.set(name, on)?;
                }
            }
            Ok(table)
        })?,
    )?;
    Ok(())
}
