// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Ped` (`romevi-script/src/api/ped.lua`): peds made in vehicles, health,
//! armour, weapons, groups, seats and tasks.

use crate::app::Hub;
use crate::world::entities::{self, Entity};
use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::entity::{Kind, Task, ped, ped_flag};
use std::sync::Weak;

use super::entity::{GONE, answer, flag, id_of, living_ped, read, server, set, word};

/// A ped's state, seat and orders.
pub(super) fn peds(name: &str, lua: &Lua, t: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (w, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        t,
        "createInVehicle",
        lua.create_function(move |_, (model, vehicle, seat): (i64, i64, i8)| {
            let shared = server(&w)?;
            let Some(vehicle) = id_of(vehicle) else {
                return Ok((None, Some("gone")));
            };
            let Some(at) = shared
                .with_entity(vehicle, |e| (e.kind == Kind::Vehicle).then(|| e.position()))
                .flatten()
            else {
                return Ok((None, Some("gone")));
            };
            let id = match shared.create_ped(&resource, model as u64, at, 0.0) {
                Ok(id) => id,
                Err(refusal) => return Ok((None, Some(word(refusal)))),
            };
            if let Err(refusal) = shared.put_ped_in_vehicle(id, vehicle, seat) {
                shared.delete_entity(id);
                return Ok((None, Some(word(refusal))));
            }
            Ok((Some(u64::from(id.get())), None))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "health",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Ped], |e| f64::from(e.health().0)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setHealth",
        lua.create_function(move |_, (id, health): (i64, f32)| {
            let ped = match living_ped(&w, id) {
                Ok(ped) => ped,
                Err(why) => return Ok((false, Some(why))),
            };
            Ok(answer(server(&w)?.set_ped_health(ped, health)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "maxHealth",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Ped], |e| f64::from(e.health().1)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setMaxHealth",
        lua.create_function(move |_, (id, max): (i64, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let max = max.clamp(1.0, ped::MAX_HEALTH) as u16;
            Ok(answer(server(&w)?.set_ped(id, |ped| ped.max_health = max)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "armour",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Ped], |e| f64::from(e.body.body)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setArmour",
        lua.create_function(move |_, (id, armour): (i64, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&w)?.set_ped_armour(id, armour)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "dead",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Ped], Entity::dead).unwrap_or(false))
        })?,
    )?;
    for (getter, setter, bit) in [
        ("invincible", "setInvincible", ped_flag::INVINCIBLE),
        ("pedFrozen", "setPedFrozen", ped_flag::FROZEN),
    ] {
        let w = world.clone();
        set(
            lua,
            t,
            getter,
            lua.create_function(move |_, id: i64| {
                Ok(read(&w, id, &[Kind::Ped], |e| {
                    e.ped().is_some_and(|p| p.flags & bit != 0)
                })
                .unwrap_or(false))
            })?,
        )?;
        let w = world.clone();
        set(
            lua,
            t,
            setter,
            lua.create_function(move |_, (id, on): (i64, bool)| {
                let Some(id) = id_of(id) else { return Ok(GONE) };
                Ok(answer(
                    server(&w)?.set_ped(id, |ped| flag(&mut ped.flags, bit, on)),
                ))
            })?,
        )?;
    }
    let w = world.clone();
    set(
        lua,
        t,
        "weapon",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Ped], |e| e.ped().map_or(0, |p| p.weapon)).filter(|w| *w != 0))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setWeapon",
        lua.create_function(move |_, (id, weapon): (i64, i64)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&w)?.set_ped(id, |ped| ped.weapon = weapon as u32),
            ))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "group",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Ped], |e| e.ped().map_or(0, |p| p.group)).filter(|g| *g != 0))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setGroup",
        lua.create_function(move |_, (id, group): (i64, i64)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&w)?.set_ped(id, |ped| ped.group = group as u32),
            ))
        })?,
    )?;
    // seat(ped): the vehicle it sits in and the seat.
    let w = world.clone();
    set(
        lua,
        t,
        "seat",
        lua.create_function(move |_, id: i64| {
            let seat = read(&w, id, &[Kind::Ped], |e| e.id)
                .and_then(|ped| server(&w).ok()?.vehicle_of(entities::holder(ped)));
            Ok((
                seat.map(|(vehicle, _)| u64::from(vehicle.get())),
                seat.map(|(_, seat)| seat),
            ))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "putIn",
        lua.create_function(move |_, (id, vehicle, seat): (i64, i64, i8)| {
            let (Some(id), Some(vehicle)) = (id_of(id), id_of(vehicle)) else {
                return Ok(GONE);
            };
            Ok(answer(server(&w)?.put_ped_in_vehicle(id, vehicle, seat)))
        })?,
    )?;
    tasks(lua, t, world)
}

/// `task(ped, name, ...)`: an order. The ped must be alive.
pub(super) fn tasks(lua: &Lua, t: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let w = world.clone();
    set(
        lua,
        t,
        "task",
        lua.create_function(
            move |_, (id, name, args): (i64, String, mlua::Variadic<Value>)| {
                let ped = match living_ped(&w, id) {
                    Ok(ped) => ped,
                    Err(why) => return Ok((false, Some(why))),
                };
                let number = |i: usize| -> f64 {
                    match args.get(i) {
                        Some(Value::Integer(n)) => *n as f64,
                        Some(Value::Number(n)) => *n,
                        _ => 0.0,
                    }
                };
                let text = |i: usize| -> String {
                    match args.get(i) {
                        Some(Value::String(s)) => s.to_string_lossy(),
                        _ => String::new(),
                    }
                };
                let shared = server(&w)?;
                let task = match name.as_str() {
                    "stand" => Some(Task::Stand),
                    "wander" => Some(Task::Wander),
                    "goTo" => Task::go_to(
                        [number(0) as f32, number(1) as f32, number(2) as f32],
                        number(3) as f32,
                    ),
                    "follow" => Task::follow(
                        number(0) as u64,
                        [number(1) as f32, number(2) as f32, number(3) as f32],
                        number(4) as f32,
                    ),
                    "enterVehicle" => match id_of(number(0) as i64) {
                        Some(vehicle) => Some(Task::EnterVehicle {
                            vehicle,
                            seat: number(1) as i8,
                        }),
                        None => return Ok(GONE),
                    },
                    "leaveVehicle" => match shared.vehicle_of(entities::holder(ped)) {
                        Some((vehicle, _)) => Some(Task::LeaveVehicle { vehicle }),
                        None => return Ok((false, None)),
                    },
                    "animation" => Some(Task::Animation {
                        dictionary: text(0),
                        name: text(1),
                        duration: number(2) as i32,
                        flags: number(3) as i32,
                        ai_flags: number(4) as i32,
                    }),
                    "combat" => Some(Task::Combat {
                        target: number(0) as u64,
                    }),
                    _ => return Err(mlua::Error::runtime("no such task")),
                };
                let Some(task) = task else {
                    return Ok((false, Some("state")));
                };
                Ok(answer(shared.give_task(ped, task)))
            },
        )?,
    )?;
    // currentTask(ped): its task's name, number and whether it ended; nothing before its first.
    let w = world.clone();
    set(
        lua,
        t,
        "currentTask",
        lua.create_function(move |_, id: i64| {
            let task = read(&w, id, &[Kind::Ped], |e| {
                e.ped().filter(|p| p.task_number != 0).map(|p| {
                    (
                        p.task.name(),
                        p.task_number,
                        p.flags & ped_flag::TASK_ENDED != 0,
                    )
                })
            })
            .flatten();
            Ok((task.map(|t| t.0), task.map(|t| t.1), task.map(|t| t.2)))
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
