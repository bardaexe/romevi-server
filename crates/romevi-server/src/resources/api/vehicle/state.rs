// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps of a vehicle for every game to show (protocol 28): its engine lock.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::Kind;
use std::sync::Weak;

use super::super::entity::{GONE, answer, id_of, read, server, set};

/// `engineLocked(id)` and `setEngineLocked(id, locked)`.
pub(super) fn state(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "engineLocked",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.detail.vehicle_detail().engine_locked
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setEngineLocked",
        lua.create_function(move |_, (id, locked): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.lock_vehicle_engine(id, locked)))
        })?,
    )?;
    Ok(())
}
