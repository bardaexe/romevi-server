// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `World`'s lasting fires, the server's half: `P.startFire(x, y, z, owner, seconds)` (the id, or
//! nil and which limit), `P.stopFire(id)`, `P.stopFiresNear(x, y, z, radius, bucket)` (how many)
//! and `P.fires()` (the resource's, by id). The class checks the arguments; a duration and a
//! radius are still held to the server's limits here.
use std::sync::Weak;
use std::time::Duration;

use romevi_script::mlua::{self, Lua, Table};

use super::super::entity::server;
use crate::app::Hub;
use crate::world::blasts::lasting::Full;
use crate::world::blasts::{MAX_FIRE_OUT_RADIUS, MAX_FIRE_SECONDS, MIN_FIRE_OUT_RADIUS};

/// Add the lasting fires' primitives of resource `name` to `table`.
pub(super) fn primitives(
    name: &str,
    lua: &Lua,
    table: &Table,
    world: &Weak<Hub>,
) -> mlua::Result<()> {
    table.set("startFire", start(name, lua, world.clone())?)?;
    let (hub, resource) = (world.clone(), name.to_owned());
    table.set(
        "stopFire",
        lua.create_function(move |_, id: u32| Ok(server(&hub)?.stop_lasting_fire(&resource, id)))?,
    )?;
    let hub = world.clone();
    table.set(
        "stopFiresNear",
        lua.create_function(
            move |_, (x, y, z, radius, bucket): (f32, f32, f32, f32, u32)| {
                let radius = within(radius, MIN_FIRE_OUT_RADIUS, MAX_FIRE_OUT_RADIUS);
                Ok(server(&hub)?.stop_fires_near([x, y, z], radius, bucket))
            },
        )?,
    )?;
    table.set("fires", listed(name, lua, world.clone())?)
}

/// `startFire(x, y, z, owner, seconds)`: the fire's id, or nil and `'server'` or `'resource'`
/// for the limit it would pass.
fn start(name: &str, lua: &Lua, hub: Weak<Hub>) -> mlua::Result<mlua::Function> {
    let resource = name.to_owned();
    lua.create_function(
        move |_, (x, y, z, owner, seconds): (f32, f32, f32, Option<u64>, f32)| {
            let seconds = within(seconds, 1.0, MAX_FIRE_SECONDS as f32);
            let duration = Duration::from_secs_f32(seconds);
            Ok(
                match server(&hub)?.start_lasting_fire(&resource, ([x, y, z], owner), duration) {
                    Ok(id) => (Some(id), None),
                    Err(Full::Server) => (None, Some("server")),
                    Err(Full::Resource) => (None, Some("resource")),
                },
            )
        },
    )
}

/// `fires()`: `{ { id, x, y, z, owner, secondsLeft }, ... }`, by id.
fn listed(name: &str, lua: &Lua, hub: Weak<Hub>) -> mlua::Result<mlua::Function> {
    let resource = name.to_owned();
    lua.create_function(move |lua, ()| {
        let list = lua.create_table()?;
        for (index, (id, at, owner, left)) in server(&hub)?
            .lasting_fires(&resource)
            .into_iter()
            .enumerate()
        {
            let entry = lua.create_table()?;
            entry.set("id", id)?;
            entry.set("x", at[0])?;
            entry.set("y", at[1])?;
            entry.set("z", at[2])?;
            entry.set("owner", owner.map(|player| player.get()))?;
            entry.set("secondsLeft", left.as_secs_f64())?;
            list.set(index + 1, entry)?;
        }
        Ok(list)
    })
}

/// `value` held to `least..=most`; `least` for one that is not a number.
fn within(value: f32, least: f32, most: f32) -> f32 {
    if value.is_nan() {
        least
    } else {
        value.clamp(least, most)
    }
}
