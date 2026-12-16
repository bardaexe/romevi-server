// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `RelationshipGroup` (`romevi-script/src/api/relationshipgroup.lua`):
//! groups added and how they feel about each other.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use std::sync::Weak;

use super::entity::{answer, server, set, word};

/// Relationship groups and how they feel about each other.
pub(super) fn groups(lua: &Lua, t: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let w = world.clone();
    set(
        lua,
        t,
        "addGroup",
        lua.create_function(move |_, name: String| {
            Ok(match server(&w)?.add_group(&name) {
                Ok(hash) => (Some(hash), None),
                Err(refusal) => (None, Some(word(refusal))),
            })
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "groupName",
        lua.create_function(move |_, hash: i64| {
            let shared = server(&w)?;
            Ok(shared.world(|world| world.relations.groups.get(&(hash as u32)).cloned()))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setFeeling",
        lua.create_function(move |_, (group, other, feeling): (i64, i64, Option<u8>)| {
            Ok(answer(server(&w)?.set_relationship(
                feeling,
                group as u32,
                other as u32,
            )))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "feeling",
        lua.create_function(move |_, (group, other): (i64, i64)| {
            Ok(server(&w)?
                .relationship(group as u32, other as u32)
                .filter(|f| *f <= 5))
        })?,
    )?;
    Ok(())
}
