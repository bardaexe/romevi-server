// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Vehicle` (`romevi-script/src/api/vehicle.lua`): engines, damage and
//! repairs, locks, wrecks, occupants, radios, emergency vehicles.

use crate::app::Hub;
use crate::world::entities::Entity;
use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::entity::{Body, Kind, vehicle_flag};
use romevi_session::{VehicleLook, vehicle_damage};
use std::sync::Weak;

use super::entity::{GONE, answer, id_of, read, server, set};

/// A vehicle's own state.
pub(super) fn vehicles(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    health(lua, table, world)?;
    damage(lua, table, world)?;
    engine_and_locks(lua, table, world)?;
    wreck_and_occupant(lua, table, world)?;
    look(lua, table, world)?;
    radio(lua, table, world)?;
    emergency(lua, table, world)?;
    Ok(())
}

/// A vehicle's radio: the station it plays (`romevi_session::radio`), as a number.
fn radio(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "radio",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.detail.radio()
            }))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setRadio",
        lua.create_function(move |_, (id, station): (i64, u32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_radio(id, station)))
        })?,
    )?;
    Ok(())
}

/// An emergency vehicle, that traffic gives way to: `emergency(id)` and `setEmergency(id, on)`.
fn emergency(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "emergency",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.detail.vehicle_flags() & vehicle_flag::EMERGENCY != 0
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setEmergency",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_emergency(id, on)))
        })?,
    )?;
    Ok(())
}

/// A vehicle's engine and body health.
fn health(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    type Read = fn(&Body) -> f32;
    let reads: [(&str, Read); 2] = [
        ("engineHealth", |body| body.engine),
        ("bodyHealth", |body| body.body),
    ];
    for (name, get) in reads {
        let hub = world.clone();
        set(
            lua,
            table,
            name,
            lua.create_function(move |_, id: i64| {
                Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                    entity.body.unpack().ok().map(|body| get(&body))
                })
                .flatten())
            })?,
        )?;
    }
    type Write = fn(&mut Body, f32);
    let writes: [(&str, Write); 2] = [
        ("setEngineHealth", |body, value| body.engine = value),
        ("setBodyHealth", |body, value| body.body = value),
    ];
    for (name, put) in writes {
        let hub = world.clone();
        set(
            lua,
            table,
            name,
            lua.create_function(move |_, (id, value): (i64, f32)| {
                let Some(id) = id_of(id) else { return Ok(GONE) };
                if read(&hub, u64::from(id.get()) as i64, &[Kind::Vehicle], |_| ()).is_none() {
                    return Ok(GONE);
                }
                Ok(answer(
                    server(&hub)?.change_entity(id, |body| put(body, value)),
                ))
            })?,
        )?;
    }
    Ok(())
}

/// A vehicle's visible damage, `damage(id)`: its broken windows, doors broken off and burst
/// tyres as lists of the game's indexes (nil when gone); and `repair(id)`.
fn damage(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "damage",
        lua.create_function(move |lua, id: i64| {
            let Some(damage) = read(&hub, id, &[Kind::Vehicle], |entity| entity.body.damage) else {
                return Ok(Value::Nil);
            };
            let (windows, doors, tyres) = vehicle_damage::parts(damage);
            let parts = lua.create_table()?;
            parts.set("windows", windows)?;
            parts.set("doors", doors)?;
            parts.set("tyres", tyres)?;
            Ok(Value::Table(parts))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "repair",
        lua.create_function(move |_, id: i64| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.repair_vehicle(id)))
        })?,
    )?;
    Ok(())
}

/// A vehicle's engine, on or off, and its locks.
fn engine_and_locks(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "engineOn",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.body.flags & romevi_session::entity::status::ENGINE != 0
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setEngineOn",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            if read(&hub, u64::from(id.get()) as i64, &[Kind::Vehicle], |_| ()).is_none() {
                return Ok(GONE);
            }
            Ok(answer(server(&hub)?.change_entity(id, |body| {
                if on {
                    body.flags |= romevi_session::entity::status::ENGINE;
                } else {
                    body.flags &= !romevi_session::entity::status::ENGINE;
                }
            })))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "locked",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| entity.locked).unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setLocked",
        lua.create_function(move |_, (id, locked): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.lock_vehicle(id, locked)))
        })?,
    )?;
    Ok(())
}

/// A vehicle destroyed, and who sits in a seat.
fn wreck_and_occupant(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "destroy",
        lua.create_function(move |_, id: i64| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            if read(&hub, u64::from(id.get()) as i64, &[Kind::Vehicle], |_| ()).is_none() {
                return Ok(GONE);
            }
            Ok(answer(server(&hub)?.wreck_vehicle(id)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "destroyed",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Vehicle], Entity::dead).unwrap_or(false))
        })?,
    )?;
    // occupant(vehicle, seat): a player's id, or a ped's (an entity id).
    let hub = world.clone();
    set(
        lua,
        table,
        "occupant",
        lua.create_function(move |_, (id, seat): (i64, i8)| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.seats.get(&seat).map(|player| player.get())
            })
            .flatten())
        })?,
    )?;
    Ok(())
}

/// A vehicle's look: `setLook(id, preset, parts)` (`preset` 0 and no parts take it away) and
/// `look(id)` (`preset, parts`, or nothing).
fn look(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "setLook",
        lua.create_function(move |lua, (id, preset, parts): (i64, u32, Value)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let parts: Vec<u32> = super::interaction::list(lua, parts)?;
            let look = (preset != 0 || !parts.is_empty()).then(|| VehicleLook::new(preset, parts));
            Ok(answer(server(&hub)?.set_vehicle_look(id, look)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "look",
        lua.create_function(move |_, id: i64| {
            let Some(id) = id_of(id) else {
                return Ok((None, None));
            };
            Ok(match server(&hub)?.vehicle_look(id) {
                Some(look) => (Some(look.preset), Some(look.parts)),
                None => (None, None),
            })
        })?,
    )
}

#[cfg(test)]
mod tests;
