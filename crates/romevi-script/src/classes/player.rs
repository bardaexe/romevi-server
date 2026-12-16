// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The primitives of `Player`, `Fight` and `World` that read or change a resource's own state
//! (`api/player.lua`, `api/fight.lua`, `api/world.lua`): the players as the server last told the
//! runtime ([`crate::Runtime::set_players`]), and orders that leave through the resource's
//! outgoing queue, for the server to carry out.
//!
//! What only the server knows (whether a player is spawned, their team, weapon and armour, the
//! world's settings) is added by the server's own initializer.
use crate::runtime::{Outbound, Resource, State};
use mlua::{Lua, LuaSerdeExt, Table, Value};
use std::sync::{Arc, Mutex, MutexGuard};

/// The most a resource's outgoing queue holds.
const OUTGOING: usize = 256;

fn lock(state: &Arc<Mutex<State>>) -> mlua::Result<MutexGuard<'_, State>> {
    state
        .lock()
        .map_err(|error| mlua::Error::runtime(error.to_string()))
}

/// Queue `out`; `false, why` when the queue is full.
fn push(state: &Arc<Mutex<State>>, out: Outbound) -> mlua::Result<(bool, Option<String>)> {
    let mut state = lock(state)?;
    if state.outgoing.len() >= OUTGOING {
        return Ok((
            false,
            Some("too much is waiting to go out; do less at once".to_owned()),
        ));
    }
    state.outgoing.push_back(out);
    Ok((true, None))
}

fn id(value: i64) -> Option<u64> {
    u64::try_from(value).ok().filter(|id| *id != 0)
}

/// What a player is as a table for `api/player.lua`, or nil.
fn info(lua: &Lua, state: &State, id: i64) -> mlua::Result<Value> {
    let Some(player) = self::id(id).and_then(|id| state.players.iter().find(|p| p.id == id)) else {
        return Ok(Value::Nil);
    };
    let table = lua.create_table()?;
    table.set("name", player.name.as_str())?;
    table.set(
        "account",
        player
            .account
            .as_ref()
            .map(|account| format!("account:{account}")),
    )?;
    table.set("identifiers", player.identifiers())?;
    table.set("admin", player.admin)?;
    if let Some([x, y, z]) = player.coords {
        table.set("position", [x, y, z])?;
    }
    table.set("dead", player.dead)?;
    table.set("health", player.health)?;
    Ok(Value::Table(table))
}

/// The primitives of this file, in a server resource's `P`.
pub(crate) fn primitives(
    resource: &Resource,
    p: &Table,
    owner: &str,
    aces: crate::ace::Aces,
) -> mlua::Result<()> {
    lookups(resource, p, aces)?;
    orders(resource, p, owner)?;
    movement(resource, p)?;
    world_orders(resource, p, owner)
}

/// `Player`'s reads: the ids, a player's table, and whether a player may do something.
fn lookups(resource: &Resource, p: &Table, aces: crate::ace::Aces) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    p.set(
        "playerIds",
        lua.create_function(move |_, ()| {
            let mut ids: Vec<u64> = lock(&state)?.players.iter().map(|p| p.id).collect();
            ids.sort_unstable();
            Ok(ids)
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "playerInfo",
        lua.create_function(move |lua, id: i64| info(lua, &*lock(&state)?, id))?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "playerAllowed",
        lua.create_function(move |_, (id, object): (i64, String)| {
            if let Err(why) = crate::ace::check_object(&object) {
                return Ok((None, Some(why)));
            }
            let principals = {
                let state = lock(&state)?;
                match self::id(id).and_then(|id| state.players.iter().find(|p| p.id == id)) {
                    Some(player) => crate::ace::player_principals(player),
                    None => return Ok((Some(false), None)),
                }
            };
            let aces = aces
                .read()
                .map_err(|error| mlua::Error::runtime(error.to_string()))?;
            Ok((Some(aces.allowed(&principals, &object)), None))
        })?,
    )?;
    Ok(())
}

/// `Player`'s orders: a kick and a command run for the player.
fn orders(resource: &Resource, p: &Table, owner: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    p.set(
        "kickPlayer",
        lua.create_function(move |_, (player, reason): (i64, String)| {
            let Some(player) = id(player) else {
                return Ok((false, None));
            };
            push(&state, Outbound::Drop { player, reason })
        })?,
    )?;
    let (state, name) = (Arc::clone(&resource.state), owner.to_owned());
    p.set(
        "playerCommand",
        lua.create_function(move |_, (player, line): (i64, String)| {
            let Some(player) = id(player) else {
                return Ok((false, None));
            };
            let line = line.trim().trim_start_matches('/');
            if line.is_empty() || line.len() > 1023 || line.chars().any(char::is_control) {
                return Ok((false, Some("one line of up to 1023 characters".to_owned())));
            }
            push(
                &state,
                Outbound::Command {
                    resource: name.clone(),
                    line: line.to_owned(),
                    player: Some(player),
                },
            )
        })?,
    )?;
    Ok(())
}

/// `Player`'s orders that place the player: spawn, despawn and teleport.
fn movement(resource: &Resource, p: &Table) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let state = Arc::clone(&resource.state);
    p.set(
        "spawnPlayer",
        lua.create_function(
            move |_, (player, x, y, z, heading): (i64, f32, f32, f32, f32)| {
                let Some(player) = id(player) else {
                    return Ok((false, None));
                };
                push(
                    &state,
                    Outbound::Spawn {
                        player,
                        position: [x, y, z],
                        heading,
                    },
                )
            },
        )?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "despawnPlayer",
        lua.create_function(move |_, player: i64| {
            let Some(player) = id(player) else {
                return Ok((false, None));
            };
            push(&state, Outbound::Despawn { player })
        })?,
    )?;
    let state = Arc::clone(&resource.state);
    p.set(
        "teleportPlayer",
        lua.create_function(move |_, (player, x, y, z): (i64, f32, f32, f32)| {
            let Some(player) = id(player) else {
                return Ok((false, None));
            };
            push(
                &state,
                Outbound::Teleport {
                    player,
                    coords: [x, y, z],
                },
            )
        })?,
    )?;
    Ok(())
}

/// `Fight`'s and `World`'s orders: a fight rule and an explosion.
fn world_orders(resource: &Resource, p: &Table, owner: &str) -> mlua::Result<()> {
    let lua = &resource.vm.lua;
    let (state, name) = (Arc::clone(&resource.state), owner.to_owned());
    p.set(
        "fightRule",
        lua.create_function(move |lua, rule: Value| {
            let rule: crate::FightRule = lua.from_value(rule)?;
            push(
                &state,
                Outbound::Fight {
                    resource: name.clone(),
                    rule,
                },
            )
        })?,
    )?;
    let (state, name) = (Arc::clone(&resource.state), owner.to_owned());
    p.set(
        "blastOrder",
        lua.create_function(move |lua, blast: Value| {
            let blast: crate::Blast = lua.from_value(blast)?;
            push(
                &state,
                Outbound::Blast {
                    resource: name.clone(),
                    blast,
                },
            )
        })?,
    )?;
    Ok(())
}
