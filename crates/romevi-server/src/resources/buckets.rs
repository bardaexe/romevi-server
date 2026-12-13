//! The script API for routing buckets (`crate::buckets`): FiveM's calls, and the time and
//! weather of a bucket, which FiveM has not. Documented in `buckets.api.toml` beside this file.
//!
//! A player is named by their server id (`source`), as `GetPlayerPed` gives it too: an entity
//! call given a player's id moves the player. Bucket 0 is the default world and follows the
//! server's time and weather; it cannot be deleted.

use std::sync::Weak;

use romevi_script::mlua::{self, Lua};
use romevi_session::PlayerId;

use crate::Shared;
use crate::buckets::{Lockdown, number};
use crate::entities::Refusal;

use super::vehicles::{entity, failure, server};

/// A bucket's number as a script gives it.
fn bucket(call: &str, value: i64) -> mlua::Result<u32> {
    number(value).ok_or_else(|| {
        mlua::Error::runtime(format!(
            "{call}: a routing bucket is a number from 0 to 4294967295, not {value}"
        ))
    })
}

/// A weather as a script gives it: the game's 32-bit key, signed or not.
fn weather(value: i64) -> mlua::Result<u32> {
    if (i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(&value) {
        Ok(value as u32)
    } else {
        Err(mlua::Error::runtime(format!(
            "SetRoutingBucketWeather: {value} is not a weather key (a 32-bit number)"
        )))
    }
}

fn refused(call: &str, why: &str) -> mlua::Error {
    mlua::Error::runtime(format!("{call}: {why}"))
}

pub(super) fn install(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let w = world.clone();
    globals.set(
        "SetPlayerRoutingBucket",
        lua.create_function(move |_, (player, to): (u64, i64)| {
            let to = bucket("SetPlayerRoutingBucket", to)?;
            server(&w)?.set_player_bucket(PlayerId::new(player), to);
            Ok(())
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetPlayerRoutingBucket",
        lua.create_function(move |_, player: u64| {
            Ok(server(&w)?
                .player_bucket(PlayerId::new(player))
                .unwrap_or(0))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetEntityRoutingBucket",
        lua.create_function(move |_, (id, to): (u64, i64)| {
            let to = bucket("SetEntityRoutingBucket", to)?;
            let shared = server(&w)?;
            match entity(id) {
                Some(id) => shared.set_entity_bucket(id, to).map_err(failure),
                // A player's ped is the player (`GetPlayerPed`).
                None if shared.set_player_bucket(PlayerId::new(id), to) => Ok(()),
                None => Err(failure(Refusal::Unknown)),
            }
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetEntityRoutingBucket",
        lua.create_function(move |_, id: u64| {
            let shared = server(&w)?;
            Ok(match entity(id) {
                Some(id) => shared.entity_bucket(id),
                None => shared.player_bucket(PlayerId::new(id)),
            }
            .unwrap_or(0))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetRoutingBucketPopulationEnabled",
        lua.create_function(move |_, (number, on): (i64, bool)| {
            let number = bucket("SetRoutingBucketPopulationEnabled", number)?;
            server(&w)?.set_bucket_population(number, on);
            Ok(())
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetRoutingBucketEntityLockdownMode",
        lua.create_function(move |_, (number, mode): (i64, String)| {
            let call = "SetRoutingBucketEntityLockdownMode";
            let number = bucket(call, number)?;
            let mode = Lockdown::parse(&mode).ok_or_else(|| {
                refused(
                    call,
                    &format!("'{mode}' is not a mode: 'strict', 'relaxed' or 'inactive'"),
                )
            })?;
            server(&w)?.set_bucket_lockdown(number, mode);
            Ok(())
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetRoutingBucketWeather",
        lua.create_function(move |_, (number, key): (i64, i64)| {
            let call = "SetRoutingBucketWeather";
            let number = bucket(call, number)?;
            server(&w)?
                .set_bucket_weather(number, weather(key)?)
                .map_err(|why| refused(call, why))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetRoutingBucketWeather",
        lua.create_function(move |_, number: i64| {
            let number = bucket("GetRoutingBucketWeather", number)?;
            Ok(i64::from(server(&w)?.bucket_sky(number).weather))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetRoutingBucketTime",
        lua.create_function(move |_, (number, hour, minute): (i64, i64, i64)| {
            let call = "SetRoutingBucketTime";
            let number = bucket(call, number)?;
            if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
                return Err(refused(
                    call,
                    &format!("{hour}:{minute} is not a time (hour 0-23, minute 0-59)"),
                ));
            }
            let seconds = (hour * 3600 + minute * 60) as u32;
            server(&w)?
                .set_bucket_time(number, seconds)
                .map_err(|why| refused(call, why))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetRoutingBucketTime",
        lua.create_function(move |_, number: i64| {
            let number = bucket("GetRoutingBucketTime", number)?;
            let seconds = server(&w)?.bucket_sky(number).seconds;
            Ok((seconds / 3600, seconds % 3600 / 60))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "FreezeRoutingBucketTime",
        lua.create_function(move |_, (number, frozen): (i64, bool)| {
            let call = "FreezeRoutingBucketTime";
            let number = bucket(call, number)?;
            server(&w)?
                .freeze_bucket_time(number, frozen)
                .map_err(|why| refused(call, why))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "DeleteRoutingBucket",
        lua.create_function(move |_, number: i64| {
            let call = "DeleteRoutingBucket";
            let number = bucket(call, number)?;
            server(&w)?
                .delete_bucket(number)
                .map_err(|why| refused(call, why))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetRoutingBuckets",
        lua.create_function(move |_, ()| Ok(server(&w)?.open_buckets()))?,
    )?;
    let w = world.clone();
    globals.set(
        "GetPlayersInRoutingBucket",
        lua.create_function(move |_, number: i64| {
            let number = bucket("GetPlayersInRoutingBucket", number)?;
            Ok(server(&w)?
                .players_in_bucket(number)
                .into_iter()
                .map(PlayerId::get)
                .collect::<Vec<_>>())
        })?,
    )?;
    Ok(())
}
