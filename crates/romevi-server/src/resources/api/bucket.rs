// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets (`crate::world::buckets`) for scripts: the `Bucket` class
//! (`romevi-script/src/api/bucket.lua`) builds on [`primitives`]. Bucket 0 is the default world
//! and follows the server's time and weather; it cannot be deleted.

use std::sync::Weak;
use std::time::Duration;

use romevi_script::mlua::{self, Lua, Table};
use romevi_session::PlayerId;

use crate::app::Hub;
use crate::world::routing::Lockdown;

use super::entity::{entity, server};

/// Seconds in an hour and in a minute, for a bucket's clock.
const SECONDS_PER_HOUR: u32 = 3600;
const SECONDS_PER_MINUTE: u32 = 60;

/// The primitives of the `Bucket` class (`romevi-script/src/api/bucket.lua`): what it needs of
/// the routing buckets, by number. The class checks its arguments; these trust them.
pub(in crate::resources) fn primitives(
    resource: &str,
    lua: &Lua,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    let primitives = romevi_script::primitives(lua)?;
    listing(lua, &primitives, world)?;
    sky(lua, &primitives, world)?;
    membership(lua, &primitives, world)?;
    systems::primitives(resource, lua, &primitives, world)
}

/// The open buckets, and who and what is in one.
fn listing(lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "bucketList",
        lua.create_function(move |_, ()| Ok(server(&hub)?.open_buckets()))?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketOpen",
        lua.create_function(move |_, number: u32| {
            Ok(server(&hub)?.open_buckets().contains(&number))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketPlayers",
        lua.create_function(move |_, number: u32| {
            Ok(server(&hub)?
                .players_in_bucket(number)
                .into_iter()
                .map(PlayerId::get)
                .collect::<Vec<_>>())
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketPopulation",
        lua.create_function(move |_, (number, on): (u32, bool)| {
            server(&hub)?.set_bucket_population(number, on);
            Ok(())
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketLockdown",
        lua.create_function(move |_, (number, mode): (u32, String)| {
            let mode = Lockdown::parse(&mode)
                .ok_or_else(|| mlua::Error::runtime(format!("'{mode}' is not a lockdown mode")))?;
            server(&hub)?.set_bucket_lockdown(number, mode);
            Ok(())
        })?,
    )?;
    Ok(())
}

/// A bucket's weather and time.
fn sky(lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "bucketWeather",
        lua.create_function(move |_, number: u32| Ok(server(&hub)?.bucket_sky(number).weather))?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketSetWeather",
        lua.create_function(
            move |_, (number, weather, seconds): (u32, u32, Option<f64>)| {
                let over = seconds
                    .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                    .map(Duration::from_secs_f64);
                server(&hub)?
                    .set_bucket_weather(number, weather, over)
                    .map_err(mlua::Error::runtime)
            },
        )?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketTime",
        lua.create_function(move |_, number: u32| {
            let seconds = server(&hub)?.bucket_sky(number).seconds;
            Ok((
                seconds / SECONDS_PER_HOUR,
                seconds % SECONDS_PER_HOUR / SECONDS_PER_MINUTE,
            ))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketSetTime",
        lua.create_function(move |_, (number, hour, minute): (u32, u32, u32)| {
            server(&hub)?
                .set_bucket_time(
                    number,
                    hour * SECONDS_PER_HOUR + minute * SECONDS_PER_MINUTE,
                )
                .map_err(mlua::Error::runtime)
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "bucketFreeze",
        lua.create_function(move |_, (number, frozen): (u32, bool)| {
            server(&hub)?
                .freeze_bucket_time(number, frozen)
                .map_err(mlua::Error::runtime)
        })?,
    )?;
    Ok(())
}

/// Closing a bucket, and which bucket a player or an entity is in.
fn membership(lua: &Lua, primitives: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "bucketClose",
        lua.create_function(move |_, number: u32| {
            server(&hub)?
                .delete_bucket(number)
                .map_err(mlua::Error::runtime)
        })?,
    )?;
    // For player:GetBucket/SetBucket and entity:GetBucket/SetBucket, which the Player and Entity
    // classes declare.
    let hub = world.clone();
    primitives.set(
        "playerBucket",
        lua.create_function(move |_, player: u64| {
            Ok(server(&hub)?.player_bucket(PlayerId::new(player)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "setPlayerBucket",
        lua.create_function(move |_, (player, number): (u64, u32)| {
            Ok(server(&hub)?.set_player_bucket(PlayerId::new(player), number))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "entityBucket",
        lua.create_function(move |_, id: u64| {
            Ok(entity(id).and_then(|id| server(&hub).ok()?.entity_bucket(id)))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "setEntityBucket",
        lua.create_function(move |_, (id, number): (u64, u32)| {
            let Some(id) = entity(id) else {
                return Ok((false, Some("gone")));
            };
            Ok(match server(&hub)?.set_entity_bucket(id, number) {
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

mod systems;

#[cfg(test)]
mod calls_tests;
#[cfg(test)]
pub(in crate::resources) mod tests;
