// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets (`crate::world::buckets`) for scripts: the `Bucket` class
//! (`romevi-script/src/api/bucket.lua`) builds on [`primitives`]. Bucket 0 is the default world
//! and follows the server's time and weather; it cannot be deleted.

use std::sync::Weak;

use romevi_script::mlua::{self, Lua};
use romevi_session::PlayerId;

use crate::app::Hub;
use crate::world::routing::Lockdown;

use super::entity::{entity, server};

/// The primitives of the `Bucket` class (`romevi-script/src/api/bucket.lua`): what it needs of
/// the routing buckets, by number. The class checks its arguments; these trust them.
pub(in crate::resources) fn primitives(lua: &Lua, world: &Weak<Hub>) -> mlua::Result<()> {
    let p = romevi_script::primitives(lua)?;
    let w = world.clone();
    p.set(
        "bucketList",
        lua.create_function(move |_, ()| Ok(server(&w)?.open_buckets()))?,
    )?;
    let w = world.clone();
    p.set(
        "bucketOpen",
        lua.create_function(move |_, number: u32| {
            Ok(server(&w)?.open_buckets().contains(&number))
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketPlayers",
        lua.create_function(move |_, number: u32| {
            Ok(server(&w)?
                .players_in_bucket(number)
                .into_iter()
                .map(PlayerId::get)
                .collect::<Vec<_>>())
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketPopulation",
        lua.create_function(move |_, (number, on): (u32, bool)| {
            server(&w)?.set_bucket_population(number, on);
            Ok(())
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketLockdown",
        lua.create_function(move |_, (number, mode): (u32, String)| {
            let mode = Lockdown::parse(&mode)
                .ok_or_else(|| mlua::Error::runtime(format!("'{mode}' is not a lockdown mode")))?;
            server(&w)?.set_bucket_lockdown(number, mode);
            Ok(())
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketWeather",
        lua.create_function(move |_, number: u32| Ok(server(&w)?.bucket_sky(number).weather))?,
    )?;
    let w = world.clone();
    p.set(
        "bucketSetWeather",
        lua.create_function(move |_, (number, weather): (u32, u32)| {
            server(&w)?
                .set_bucket_weather(number, weather)
                .map_err(mlua::Error::runtime)
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketTime",
        lua.create_function(move |_, number: u32| {
            let seconds = server(&w)?.bucket_sky(number).seconds;
            Ok((seconds / 3600, seconds % 3600 / 60))
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketSetTime",
        lua.create_function(move |_, (number, hour, minute): (u32, u32, u32)| {
            server(&w)?
                .set_bucket_time(number, hour * 3600 + minute * 60)
                .map_err(mlua::Error::runtime)
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketFreeze",
        lua.create_function(move |_, (number, frozen): (u32, bool)| {
            server(&w)?
                .freeze_bucket_time(number, frozen)
                .map_err(mlua::Error::runtime)
        })?,
    )?;
    let w = world.clone();
    p.set(
        "bucketClose",
        lua.create_function(move |_, number: u32| {
            server(&w)?
                .delete_bucket(number)
                .map_err(mlua::Error::runtime)
        })?,
    )?;
    // For player:GetBucket/SetBucket and entity:GetBucket/SetBucket, which the Player and Entity
    // classes declare.
    let w = world.clone();
    p.set(
        "playerBucket",
        lua.create_function(move |_, player: u64| {
            Ok(server(&w)?.player_bucket(PlayerId::new(player)))
        })?,
    )?;
    let w = world.clone();
    p.set(
        "setPlayerBucket",
        lua.create_function(move |_, (player, number): (u64, u32)| {
            Ok(server(&w)?.set_player_bucket(PlayerId::new(player), number))
        })?,
    )?;
    let w = world.clone();
    p.set(
        "entityBucket",
        lua.create_function(move |_, id: u64| {
            Ok(entity(id).and_then(|id| server(&w).ok()?.entity_bucket(id)))
        })?,
    )?;
    let w = world.clone();
    p.set(
        "setEntityBucket",
        lua.create_function(move |_, (id, number): (u64, u32)| {
            let Some(id) = entity(id) else {
                return Ok((false, Some("gone")));
            };
            Ok(match server(&w)?.set_entity_bucket(id, number) {
                Ok(()) => (true, None),
                Err(_) => (false, Some("gone")),
            })
        })?,
    )?;
    Ok(())
}

/// The hooks the server's bucket events raise: `Bucket.OnClosed` when a bucket closed.
pub(in crate::resources) fn hooks(
    runtime: &mut romevi_script::Runtime,
    event: &romevi_session::resource::Event,
) {
    if event.name == crate::world::buckets::CLOSED && runtime.listens_to("Bucket.OnClosed") {
        runtime.fire("Bucket.OnClosed", &event.args);
    }
}

#[cfg(test)]
mod calls_tests;
#[cfg(test)]
pub(in crate::resources) mod tests;
