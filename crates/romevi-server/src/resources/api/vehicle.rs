// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Vehicle` (`romevi-script/src/api/vehicle.lua`): engines, locks, wrecks,
//! occupants, radios, doors, emergency vehicles; the engine lock, dirt and plate in
//! `state`, the broken parts in `condition`.

use crate::app::Hub;
use crate::world::entities::Entity;
use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::VehicleLook;
use romevi_session::entity::{Body, Kind, Take, door, status, take};
use std::sync::Weak;

use super::entity::{GONE, answer, id_of, read, server, set};

/// A vehicle's own state.
pub(super) fn vehicles(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    health(lua, table, world)?;
    engine_and_locks(lua, table, world)?;
    wreck_and_occupant(lua, table, world)?;
    look(lua, table, world)?;
    parts::parts(lua, table, world)?;
    radio(lua, table, world)?;
    emergency(lua, table, world)?;
    state::state(lua, table, world)?;
    doors(lua, table, world)?;
    condition::condition(lua, table, world)?;
    weapon_ammo(lua, table, world)?;
    Ok(())
}

/// The bit of door `door` (`romevi_session::entity::door`), or an error for a number the body
/// has no door for (the class file raises first).
fn door_bit(door: i64) -> mlua::Result<u32> {
    u8::try_from(door)
        .ok()
        .filter(|door| *door < door::COUNT)
        .map(|door| 1u32 << door)
        .ok_or_else(|| mlua::Error::runtime("no such door"))
}

/// A vehicle's doors, open or shut, as the server has them: `doorOpen(id, door)`,
/// `openDoors(id)` (the open doors' numbers, rising) and `setDoorOpen(id, door, open)`.
fn doors(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "doorOpen",
        lua.create_function(move |_, (id, door): (i64, i64)| {
            let bit = door_bit(door)?;
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.body.doors & bit != 0
            })
            .unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "openDoors",
        lua.create_function(move |lua, id: i64| {
            let doors = read(&hub, id, &[Kind::Vehicle], |entity| entity.body.doors).unwrap_or(0);
            lua.create_sequence_from((0..door::COUNT).filter(|door| doors & 1 << door != 0))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setDoorOpen",
        lua.create_function(move |_, (id, door, open): (i64, i64, bool)| {
            let bit = door_bit(door)?;
            let Some(flags) = read(&hub, id, &[Kind::Vehicle], |entity| entity.body.flags) else {
                return Ok(GONE);
            };
            if flags & status::DESTROYED != 0 {
                return Ok((false, Some("destroyed")));
            }
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.change_entity(
                id,
                Take::doors(bit),
                |body| {
                    body.doors = if open {
                        body.doors | bit
                    } else {
                        body.doors & !bit
                    };
                },
            )))
        })?,
    )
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
                entity.detail.vehicle_detail().emergency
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

/// The rounds of a vehicle's own weapons: `weaponAmmo(id, weapon)` (nil: no end of them) and
/// `setWeaponAmmo(id, weapon, rounds?)`.
fn weapon_ammo(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "weaponAmmo",
        lua.create_function(move |_, (id, weapon): (i64, i64)| {
            Ok(read(&hub, id, &[Kind::Vehicle], |entity| {
                entity.weapon_ammo.get(&(weapon as u32)).copied()
            })
            .flatten())
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setWeaponAmmo",
        lua.create_function(move |_, (id, weapon, rounds): (i64, i64, Option<u32>)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_vehicle_ammo(
                id,
                weapon as u32,
                rounds,
            )))
        })?,
    )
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
    let writes: [(&str, u8, Write); 2] = [
        ("setEngineHealth", take::ENGINE_HEALTH, |body, value| {
            body.engine = value;
        }),
        ("setBodyHealth", take::BODY_HEALTH, |body, value| {
            body.body = value;
        }),
    ];
    for (name, part, put) in writes {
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
                Ok(answer(server(&hub)?.change_entity(
                    id,
                    Take::parts(part),
                    |body| put(body, value),
                )))
            })?,
        )?;
    }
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
            Ok(answer(server(&hub)?.set_engine_on(id, on)))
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

mod condition;
mod parts;
pub(in crate::resources) mod proposals;
mod state;
#[cfg(test)]
mod tests;
