// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `setPlayerShape` and `playerShape`, for `player:SetShape` and `GetShape`: a player's build and
//! size, kept by the world (`set_player_shape`) with the resource that set it and told to every
//! game. Only with the server's world.
//!
//! - `P.setPlayerShape(id, shape)`: `shape` maps body controls to offsets, and `size` to a factor
//!   (the Lua side checked the kinds); nil or an empty table gives the player their character's
//!   own build back. `true`, or `false, 'gone'`; a shape that does not check raises.
//! - `P.playerShape(id)`: the shape as such a table, or nil when no resource set one.
use crate::world::rules::ShapeRefused;
use romevi_script::mlua;
use romevi_session::PlayerId;
use romevi_session::shape::Shape;
use std::sync::Weak;

/// The key of a shape's table that holds its size.
const SIZE: &str = "size";

/// The player a script's number names; none for 0 or a number that is no id.
fn player(id: i64) -> Option<PlayerId> {
    u64::try_from(id)
        .ok()
        .filter(|id| *id != 0)
        .map(PlayerId::new)
}

/// The shape a script's table gives, its controls in the order of their keys.
fn shape_of(table: Option<mlua::Table>) -> mlua::Result<Shape> {
    let mut shape = Shape::default();
    let Some(table) = table else {
        return Ok(shape);
    };
    for pair in table.pairs::<String, f32>() {
        let (key, value) = pair?;
        if key == SIZE {
            shape.size = Some(value);
        } else {
            shape.controls.push((key, value));
        }
    }
    shape.controls.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(shape)
}

/// A shape as a script's table.
fn table_of(lua: &mlua::Lua, shape: &Shape) -> mlua::Result<mlua::Table> {
    let table = lua.create_table()?;
    for (key, offset) in &shape.controls {
        table.set(key.as_str(), *offset)?;
    }
    if let Some(size) = shape.size {
        table.set(SIZE, size)?;
    }
    Ok(table)
}

/// Add the primitives of this file to `primitives`; nothing without a world (the tests' hosts).
pub(super) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let (hub, resource) = (world.clone(), name.to_owned());
    primitives.set(
        "setPlayerShape",
        lua.create_function(move |_, (id, table): (i64, Option<mlua::Table>)| {
            let shape = shape_of(table)?;
            let gone = (false, Some("gone"));
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(gone);
            };
            match shared.decide(|world| world.set_player_shape(id, &resource, shape)) {
                Ok(()) => Ok((true, None)),
                Err(ShapeRefused::Gone) => Ok(gone),
                Err(ShapeRefused::Shape(wrong)) => Err(mlua::Error::runtime(wrong.to_string())),
            }
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "playerShape",
        lua.create_function(move |lua, id: i64| {
            let (Some(id), Some(shared)) = (player(id), hub.upgrade()) else {
                return Ok(None);
            };
            let shape = shared.world(|world| world.shapes.get(id).cloned());
            shape.map(|shape| table_of(lua, &shape)).transpose()
        })?,
    )?;
    Ok(())
}
