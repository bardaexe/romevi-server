// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `RelationshipGroup` (`romevi-script/src/api/relationshipgroup.lua`):
//! groups added and how they feel about each other.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use std::sync::Weak;

use super::entity::{answer, server, set, word};
use crate::world::rules::peds::MAX_RELATION;

/// Relationship groups and how they feel about each other.
pub(super) fn groups(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "addGroup",
        lua.create_function(move |_, name: String| {
            Ok(match server(&hub)?.add_group(&name) {
                Ok(hash) => (Some(hash), None),
                Err(refusal) => (None, Some(word(refusal))),
            })
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "groupName",
        lua.create_function(move |_, hash: i64| {
            let shared = server(&hub)?;
            Ok(shared.world(|world| world.relations.groups.get(&(hash as u32)).cloned()))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setFeeling",
        lua.create_function(move |_, (group, other, feeling): (i64, i64, Option<u8>)| {
            Ok(answer(server(&hub)?.set_relationship(
                feeling,
                group as u32,
                other as u32,
            )))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "feeling",
        lua.create_function(move |_, (group, other): (i64, i64)| {
            Ok(server(&hub)?
                .relationship(group as u32, other as u32)
                .filter(|feeling| *feeling <= MAX_RELATION))
        })?,
    )?;
    Ok(())
}
