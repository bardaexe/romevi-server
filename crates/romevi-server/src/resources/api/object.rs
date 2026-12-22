// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Object` (`romevi-script/src/api/object.lua`): whether a prop is
//! frozen in place, and whether anything collides with it.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::{Kind, object_flag};
use std::sync::Weak;

use super::entity::{GONE, answer, id_of, read, server, set};

/// `Object`'s primitives.
pub(super) fn objects(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "objectFrozen",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Object], |entity| {
                entity
                    .object()
                    .is_some_and(|object| object.flags & object_flag::FROZEN != 0)
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setObjectFrozen",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_object_flag(
                id,
                None,
                object_flag::FROZEN,
                on,
            )))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "objectCollision",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Object], |entity| {
                entity
                    .object()
                    .is_some_and(|object| object.flags & object_flag::NO_COLLISION == 0)
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setObjectCollision",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_object_flag(
                id,
                None,
                object_flag::NO_COLLISION,
                !on,
            )))
        })?,
    )?;
    Ok(())
}
