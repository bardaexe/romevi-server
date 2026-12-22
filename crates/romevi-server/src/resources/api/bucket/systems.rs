// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game-system primitives of `Bucket` (`bucket:SetGameSystem`, `IsGameSystemEnabled`,
//! `GetGameSystems`): this resource's rule for a place type or a game system in every game of
//! one routing bucket, laid over the owner's switches; a player's own rule beats it
//! (`crate::app::Hub::set_game_system`).
//!
//! - `P.bucketSetGameSystem(number, name, on)`: `true`, or `false, closest` when `name` is no
//!   place type and no game system. `on` nil takes this resource's rule back.
//! - `P.bucketGameSystem(number, name)`: what a game in the bucket is told, or `nil, closest`.
//! - `P.bucketGameSystems(number)`: every place type and game system with its switch.
use std::sync::Weak;

use romevi_script::mlua::{self, Lua, Table};

use crate::app::Hub;
use crate::world::features::{closest_overridable, rules::Scope};
use crate::world::rules::systems::Refused;

use crate::resources::api::entity::server;

pub(in crate::resources) fn primitives(
    resource: &str,
    lua: &Lua,
    primitives: &Table,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let (hub, resource) = (world.clone(), resource.to_owned());
    primitives.set(
        "bucketSetGameSystem",
        lua.create_function(move |_, (number, name, on): (u32, String, Option<bool>)| {
            let scope = Scope::Bucket(number);
            Ok(
                match server(&hub)?.set_game_system(&resource, scope, &name, on) {
                    Ok(()) => (true, None),
                    Err(Refused::Unknown { closest }) => (false, Some(closest)),
                    Err(Refused::Gone) => (false, None),
                },
            )
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketGameSystem",
        lua.create_function(move |_, (number, name): (u32, String)| {
            Ok(
                match server(&hub)?.features_in_bucket(number).switch(&name) {
                    Some(on) => (Some(on), None),
                    None => (None, Some(closest_overridable(&name))),
                },
            )
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketGameSystems",
        lua.create_function(move |lua, number: u32| {
            let table = lua.create_table()?;
            for (name, on) in server(&hub)?.features_in_bucket(number).switches() {
                table.set(name, on)?;
            }
            Ok(table)
        })?,
    )?;
    Ok(())
}
