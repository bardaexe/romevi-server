// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The spectating primitives of `Player` (`player:Spectate`, `StopSpectating`, `IsSpectating`):
//! the rules are `crate::world::spectators` and the world's `rules/spectators.rs`, kept with
//! the world because its views and its picks of a game near a place read them. Only with the
//! server's world.
//!
//! - `P.spectate(id, feed)`: `feed` is `{ point = {x, y, z}, look = {x, y, z}? }`,
//!   `{ player = id }` or `{ entity = id }`. `true`, or `false` and why: `gone`, `not-spawned`,
//!   `bucket`, `not-yours`, `above` or `refused`.
//! - `P.stopSpectating(id)`: `true` (also for one who is no spectator), or `false` and why.
//! - `P.playerSpectating(id)`: whether they are a spectator now.
use crate::app::Hub;
use crate::world::spectators::{Feed, Refused};
use romevi_script::mlua;
use romevi_session::PlayerId;
use std::sync::Weak;

/// The player of a script's id; none for 0 or a negative number.
fn player(value: i64) -> Option<PlayerId> {
    u64::try_from(value)
        .ok()
        .filter(|id| *id != 0)
        .map(PlayerId::new)
}

/// What a script is told of a refusal.
fn reason(refused: Refused) -> &'static str {
    match refused {
        Refused::NotYours => "not-yours",
        Refused::Gone => "gone",
        Refused::NotSpawned => "not-spawned",
        Refused::Bucket => "bucket",
        Refused::Unwatchable => "refused",
        Refused::Above => "above",
    }
}

/// A place from a script's `{x, y, z}`.
fn place(table: &mlua::Table) -> mlua::Result<[f32; 3]> {
    Ok([table.get(1)?, table.get(2)?, table.get(3)?])
}

/// The feed a script's table names; none when it names nothing to follow (the Lua side checked
/// its kind).
fn feed(table: &mlua::Table) -> mlua::Result<Option<Feed>> {
    if let Some(point) = table.get::<Option<mlua::Table>>("point")? {
        let look = table.get::<Option<mlua::Table>>("look")?;
        let look = look.map(|look| place(&look)).transpose()?;
        return Ok(Some(Feed::Point {
            at: place(&point)?,
            look,
        }));
    }
    if let Some(other) = table.get::<Option<i64>>("player")? {
        return Ok(player(other).map(Feed::Player));
    }
    let entity = table.get::<Option<i64>>("entity")?;
    Ok(entity
        .and_then(|id| u64::try_from(id).ok())
        .and_then(super::super::entity::entity)
        .map(Feed::Entity))
}

/// What a script is given back: `true`, or `false` and why.
fn answer(made: Result<(), Refused>) -> (bool, Option<&'static str>) {
    match made {
        Ok(()) => (true, None),
        Err(refused) => (false, Some(reason(refused))),
    }
}

/// Add the primitives of this file to `primitives`, for resource `name`; nothing without a
/// world (the tests' hosts).
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let (hub, owner) = (world.clone(), name.to_owned());
    primitives.set(
        "spectate",
        lua.create_function(move |_, (id, table): (i64, mlua::Table)| {
            let feed = feed(&table)?;
            let (Some(id), Some(feed), Some(shared)) = (player(id), feed, hub.upgrade()) else {
                return Ok(answer(Err(Refused::Gone)));
            };
            let requires_spawn = shared.requires_spawn();
            Ok(answer(shared.decide(|world| {
                world.spectate(id, &owner, feed, requires_spawn)
            })))
        })?,
    )?;
    let (hub, owner) = (world.clone(), name.to_owned());
    primitives.set(
        "stopSpectating",
        lua.create_function(move |_, id: i64| {
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(answer(Err(Refused::Gone)));
            };
            Ok(answer(
                shared.decide(|world| world.stop_spectating(id, &owner)),
            ))
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "playerSpectating",
        lua.create_function(move |_, id: i64| {
            Ok(player(id)
                .zip(hub.upgrade())
                .is_some_and(|(id, shared)| shared.world(|world| world.watches(id))))
        })?,
    )?;
    Ok(())
}
