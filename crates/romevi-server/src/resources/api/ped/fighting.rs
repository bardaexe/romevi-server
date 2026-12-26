// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped in a fight: `knockDown(id, ms)` (it falls and gets up by itself, or why not), and its
//! fight style, `fightStyle(id)` (the hash, or nothing for its own) and
//! `setFightStyle(id, style)` (0 gives it its own back).

use crate::app::Hub;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::Kind;
use std::sync::Weak;

use super::super::entity::{GONE, answer, id_of, living_ped, read, server, set};

/// A ped's fall and its fight style.
pub(super) fn fighting(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    knock_down(lua, table, world)?;
    fight_style(lua, table, world)
}

fn knock_down(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "knockDown",
        lua.create_function(move |_, (id, ms): (i64, u16)| {
            let ped = match living_ped(&hub, id) {
                Ok(ped) => ped,
                Err(why) => return Ok((false, Some(why))),
            };
            Ok(match server(&hub)?.knock_down(ped, ms) {
                Ok(()) => (true, None),
                Err(refused) => (false, Some(refused.word())),
            })
        })?,
    )
}

fn fight_style(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "fightStyle",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Ped], |entity| {
                entity.ped().map_or(0, |ped| ped.fight_style)
            })
            .filter(|style| *style != 0))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setFightStyle",
        lua.create_function(move |_, (id, style): (i64, u32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&hub)?.set_ped(id, |ped| ped.fight_style = style),
            ))
        })?,
    )
}
