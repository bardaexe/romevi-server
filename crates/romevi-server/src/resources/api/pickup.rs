// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Pickup` (`romevi-script/src/api/pickup.lua`): whether a pickup can
//! be taken now.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::{Kind, Role, object_flag};
use std::sync::Weak;

use super::entity::{read, set};

/// `Pickup`'s primitives.
pub(super) fn pickups(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "available",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Object], |entity| {
                entity.object().is_some_and(|object| {
                    object.role == Role::Pickup && object.flags & object_flag::HIDDEN == 0
                })
            })
            .unwrap_or(false))
        })?,
    )?;
    Ok(())
}
