// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Vehicle` (`romevi-script/src/api/vehicle.lua`): engines, locks, wrecks,
//! occupants.

use crate::app::Hub;
use crate::world::entities::Entity;
use romevi_script::mlua::{self, Lua, Table};
use romevi_session::entity::{Body, Kind};
use std::sync::Weak;

use super::entity::{GONE, answer, id_of, read, server, set};

/// A vehicle's own state.
pub(super) fn vehicles(lua: &Lua, t: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    type Read = fn(&Body) -> f32;
    let reads: [(&str, Read); 2] = [("engineHealth", |b| b.engine), ("bodyHealth", |b| b.body)];
    for (name, get) in reads {
        let w = world.clone();
        set(
            lua,
            t,
            name,
            lua.create_function(move |_, id: i64| {
                Ok(read(&w, id, &[Kind::Vehicle], |e| {
                    e.body.unpack().ok().map(|b| get(&b))
                })
                .flatten())
            })?,
        )?;
    }
    type Write = fn(&mut Body, f32);
    let writes: [(&str, Write); 2] = [
        ("setEngineHealth", |b, v| b.engine = v),
        ("setBodyHealth", |b, v| b.body = v),
    ];
    for (name, put) in writes {
        let w = world.clone();
        set(
            lua,
            t,
            name,
            lua.create_function(move |_, (id, value): (i64, f32)| {
                let Some(id) = id_of(id) else { return Ok(GONE) };
                if read(&w, u64::from(id.get()) as i64, &[Kind::Vehicle], |_| ()).is_none() {
                    return Ok(GONE);
                }
                Ok(answer(
                    server(&w)?.change_entity(id, |body| put(body, value)),
                ))
            })?,
        )?;
    }
    let w = world.clone();
    set(
        lua,
        t,
        "engineOn",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Vehicle], |e| {
                e.body.flags & romevi_session::entity::status::ENGINE != 0
            })
            .unwrap_or(false))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setEngineOn",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            if read(&w, u64::from(id.get()) as i64, &[Kind::Vehicle], |_| ()).is_none() {
                return Ok(GONE);
            }
            Ok(answer(server(&w)?.change_entity(id, |body| {
                if on {
                    body.flags |= romevi_session::entity::status::ENGINE;
                } else {
                    body.flags &= !romevi_session::entity::status::ENGINE;
                }
            })))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "locked",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Vehicle], |e| e.locked).unwrap_or(false))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setLocked",
        lua.create_function(move |_, (id, locked): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&w)?.lock_vehicle(id, locked)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "destroy",
        lua.create_function(move |_, id: i64| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            if read(&w, u64::from(id.get()) as i64, &[Kind::Vehicle], |_| ()).is_none() {
                return Ok(GONE);
            }
            Ok(answer(server(&w)?.wreck_vehicle(id)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "destroyed",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Vehicle], Entity::dead).unwrap_or(false))
        })?,
    )?;
    // occupant(vehicle, seat): a player's id, or a ped's (an entity id).
    let w = world.clone();
    set(
        lua,
        t,
        "occupant",
        lua.create_function(move |_, (id, seat): (i64, i8)| {
            Ok(read(&w, id, &[Kind::Vehicle], |e| {
                e.seats.get(&seat).map(|p| p.get())
            })
            .flatten())
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
