// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `RelationshipGroup` (`romevi-script/src/api/relationshipgroup.lua`):
//! groups added and how they feel about each other.

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use std::sync::Weak;

use super::entity::{server, set, word};
use crate::world::peds::FeelingRefusal;
use crate::world::rules::peds::MAX_RELATION;

/// What `setFeeling` answers: whether it was set, the refusal's word, and for `held` the
/// resource that holds the feeling.
type FeelingAnswer = (bool, Option<&'static str>, Option<String>);

/// Relationship groups and how they feel about each other, as resource `name` sets them.
pub(super) fn groups(name: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    adding(name, lua, table, world)?;
    feelings(name, lua, table, world)
}

/// Groups added by name or named by hash, and a group's name.
fn adding(resource: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, owner) = (world.clone(), resource.to_owned());
    set(
        lua,
        table,
        "addGroup",
        lua.create_function(move |_, name: String| {
            Ok(match server(&hub)?.add_group(&name, &owner) {
                Ok(hash) => (Some(hash), None),
                Err(refusal) => (None, Some(word(refusal))),
            })
        })?,
    )?;
    let (hub, owner) = (world.clone(), resource.to_owned());
    set(
        lua,
        table,
        "addGroupHash",
        lua.create_function(move |_, hash: i64| {
            Ok(match server(&hub)?.add_group_hash(hash as u32, &owner) {
                Ok(()) => (true, None),
                Err(refusal) => (false, Some(word(refusal))),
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
            Ok(shared.world(|world| {
                let group = world.relations.groups.get(&(hash as u32));
                group.map(|group| group.name.clone())
            }))
        })?,
    )?;
    Ok(())
}

/// How one group feels about another: set, cleared and read.
fn feelings(resource: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, owner) = (world.clone(), resource.to_owned());
    set(
        lua,
        table,
        "setFeeling",
        lua.create_function(move |_, (group, other, feeling): (i64, i64, Option<u8>)| {
            let pair = (group as u32, other as u32);
            let answer: FeelingAnswer = match server(&hub)?.set_relationship(feeling, pair, &owner)
            {
                Ok(()) => (true, None, None),
                Err(FeelingRefusal::Refused(refusal)) => (false, Some(word(refusal)), None),
                Err(FeelingRefusal::Held(holder)) => (false, Some("held"), Some(holder)),
            };
            Ok(answer)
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
