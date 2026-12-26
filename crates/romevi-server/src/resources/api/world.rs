// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `World`'s map objects (`romevi-script/src/api/world.lua`): the map's
//! broken and looted objects the server holds (`crate::world::objects::map`), read, set and put
//! back by bucket (`P.mapObjects`, `P.setMapObject`, `P.resetMapObjects`), and its lasting fires
//! (`fires`). The class checks its arguments; these trust them. Its explosions are
//! `romevi-script`'s, and its hooks are fired by `api/player.rs`.

use std::sync::Weak;

use romevi_script::mlua::{self, Lua};
use romevi_session::map_object::MapObject;

use super::entity::server;
use crate::app::Hub;

/// The arguments of `P.resetMapObjects`: the bucket, then a place and a radius or none.
type ResetArgs = (u32, Option<f32>, Option<f32>, Option<f32>, Option<f32>);

/// Add the map objects' and the lasting fires' primitives to resource `name`'s `P`.
pub(in crate::resources) fn primitives(
    name: &str,
    lua: &Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let table = romevi_script::primitives(lua)?;
    table.set("mapObjects", map_objects(lua, world.clone())?)?;
    table.set("setMapObject", set_map_object(lua, world.clone())?)?;
    table.set("resetMapObjects", reset_map_objects(lua, world.clone())?)?;
    fires::primitives(name, lua, &table, world)
}

/// `mapObjects(bucket, x, y, z, radius)`: `{ { model, x, y, z, state }, ... }`, nearest first.
fn map_objects(lua: &Lua, hub: Weak<Hub>) -> mlua::Result<mlua::Function> {
    lua.create_function(
        move |lua, (bucket, x, y, z, radius): (u32, f32, f32, f32, f32)| {
            let list = lua.create_table()?;
            for (index, object) in server(&hub)?
                .map_objects(bucket, [x, y, z], radius)
                .into_iter()
                .enumerate()
            {
                let entry = lua.create_table()?;
                entry.set("model", object.model as i64)?;
                entry.set("x", object.position[0])?;
                entry.set("y", object.position[1])?;
                entry.set("z", object.position[2])?;
                entry.set("state", object.state)?;
                list.set(index + 1, entry)?;
            }
            Ok(list)
        },
    )
}

/// `setMapObject(bucket, model, x, y, z, state)`: false for an object that is not one.
fn set_map_object(lua: &Lua, hub: Weak<Hub>) -> mlua::Result<mlua::Function> {
    lua.create_function(
        move |_, (bucket, model, x, y, z, state): (u32, i64, f32, f32, f32, u8)| {
            let object = MapObject {
                model: model as u64,
                position: [x, y, z],
                state,
            };
            if !object.valid() {
                return Ok(false);
            }
            server(&hub)?.set_map_object(bucket, object);
            Ok(true)
        },
    )
}

/// `resetMapObjects(bucket, x?, y?, z?, radius?)`: how many were put back.
fn reset_map_objects(lua: &Lua, hub: Weak<Hub>) -> mlua::Result<mlua::Function> {
    lua.create_function(move |_, (bucket, x, y, z, radius): ResetArgs| {
        let area = match (x, y, z, radius) {
            (Some(x), Some(y), Some(z), Some(radius)) => Some(([x, y, z], radius)),
            _ => None,
        };
        Ok(server(&hub)?.reset_map_objects(bucket, area))
    })
}

mod fires;
#[cfg(test)]
mod tests;
