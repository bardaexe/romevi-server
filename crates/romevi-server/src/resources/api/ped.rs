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
use super::player::look::{colours, look};

/// What `revive` answers for a ped that is not dead.
const ALIVE: &str = "alive";

/// A ped's state, seat and orders.
pub(super) fn peds(name: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    seating(name, lua, table, world)?;
    health(lua, table, world)?;
    armour_and_flags(lua, table, world)?;
    weapon_and_group(lua, table, world)?;
    skin(lua, table, world)?;
    tasks(lua, table, world)
}

/// A ped's look: `setSkin(id, model, pieces, colours, height)` (model 0 takes it away; `colours` a
/// piece then its key, again and again; `height` 0: the model's own) and `skin(id)` (`model,
/// pieces, colours, height`, or nothing).
fn skin(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "setSkin",
        lua.create_function(move |_, args: (i64, i64, Vec<i64>, Vec<i64>, i64)| {
            let (id, model, pieces, colours, height) = args;
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let skin = match model {
                0 => None,
                _ => match look(model, pieces, colours, height) {
                    Ok(skin) => Some(skin),
                    Err(_) => return Ok((false, Some("state"))),
                },
            };
            Ok(answer(server(&hub)?.set_ped_look(id, skin)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "skin",
        lua.create_function(move |_, id: i64| {
            let Some(id) = id_of(id) else {
                return Ok((None, None, None, 0));
            };
            Ok(match server(&hub)?.ped_look(id) {
                Some(skin) => (
                    Some(skin.model as i64),
                    Some(skin.pieces.clone()),
                    Some(colours(&skin)),
                    skin.height,
                ),
                None => (None, None, None, 0),
            })
        })?,
    )
}

/// Peds made in a vehicle by resource `name`, and the vehicle and seat a ped is in.
fn seating(name: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        table,
        "createInVehicle",
        lua.create_function(move |_, (model, vehicle, seat): (i64, i64, i8)| {
            let shared = server(&hub)?;
            let Some(vehicle) = id_of(vehicle) else {
                return Ok((None, Some("gone")));
            };
            let Some(at) = shared
                .with_entity(vehicle, |entity| {
                    (entity.kind == Kind::Vehicle).then(|| entity.position())
                })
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
    // seat(ped): the vehicle it sits in and the seat.
    let hub = world.clone();
    set(
        lua,
        table,
        "seat",
        lua.create_function(move |_, id: i64| {
            let seat = read(&hub, id, &[Kind::Ped], |entity| entity.id)
                .and_then(|ped| server(&hub).ok()?.vehicle_of(entities::holder(ped)));
            Ok((
                seat.map(|(vehicle, _)| u64::from(vehicle.get())),
                seat.map(|(_, seat)| seat),
            ))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "putIn",
        lua.create_function(move |_, (id, vehicle, seat): (i64, i64, i8)| {
            let (Some(id), Some(vehicle)) = (id_of(id), id_of(vehicle)) else {
                return Ok(GONE);
            };
            Ok(answer(server(&hub)?.put_ped_in_vehicle(id, vehicle, seat)))
        })?,
    )?;
    Ok(())
}

/// A ped's health, the most it can have, and its life given back.
fn health(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "health",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Ped], |entity| {
                f64::from(entity.health().0)
            }))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setHealth",
        lua.create_function(move |_, (id, health): (i64, f32)| {
            let ped = match living_ped(&hub, id) {
                Ok(ped) => ped,
                Err(why) => return Ok((false, Some(why))),
            };
            Ok(answer(server(&hub)?.set_ped_health(ped, health)))
        })?,
    )?;
    // revive(id, health?): only a dead ped; a living one answers `alive`.
    let hub = world.clone();
    set(
        lua,
        table,
        "revive",
        lua.create_function(move |_, (id, health): (i64, Option<f32>)| {
            let ped = match living_ped(&hub, id) {
                Ok(_) => return Ok((false, Some(ALIVE))),
                Err("dead") => id_of(id),
                Err(why) => return Ok((false, Some(why))),
            };
            let Some(ped) = ped else { return Ok(GONE) };
            Ok(answer(server(&hub)?.revive_ped(ped, health)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "maxHealth",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Ped], |entity| {
                f64::from(entity.health().1)
            }))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setMaxHealth",
        lua.create_function(move |_, (id, max): (i64, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let max = max.clamp(1.0, ped::MAX_HEALTH) as u16;
            Ok(answer(
                server(&hub)?.set_ped(id, |ped| ped.max_health = max),
            ))
        })?,
    )?;
    Ok(())
}

/// A ped's armour, whether it is dead, and its flags (invincible, frozen).
fn armour_and_flags(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "armour",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Ped], |entity| {
                f64::from(entity.body.body)
            }))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setArmour",
        lua.create_function(move |_, (id, armour): (i64, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_ped_armour(id, armour)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "dead",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Ped], Entity::dead).unwrap_or(false))
        })?,
    )?;
    for (getter, setter, bit) in [
        ("invincible", "setInvincible", ped_flag::INVINCIBLE),
        ("pedFrozen", "setPedFrozen", ped_flag::FROZEN),
    ] {
        let hub = world.clone();
        set(
            lua,
            table,
            getter,
            lua.create_function(move |_, id: i64| {
                Ok(read(&hub, id, &[Kind::Ped], |entity| {
                    entity.ped().is_some_and(|ped| ped.flags & bit != 0)
                })
                .unwrap_or(false))
            })?,
        )?;
        let hub = world.clone();
        set(
            lua,
            table,
            setter,
            lua.create_function(move |_, (id, on): (i64, bool)| {
                let Some(id) = id_of(id) else { return Ok(GONE) };
                Ok(answer(
                    server(&hub)?.set_ped(id, |ped| flag(&mut ped.flags, bit, on)),
                ))
            })?,
        )?;
    }
    Ok(())
}

/// A ped's weapon and its relationship group.
fn weapon_and_group(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "weapon",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Ped], |entity| {
                entity.ped().map_or(0, |ped| ped.weapon)
            })
            .filter(|weapon| *weapon != 0))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setWeapon",
        lua.create_function(move |_, (id, weapon): (i64, i64)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&hub)?.set_ped(id, |ped| ped.weapon = weapon as u32),
            ))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "group",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[Kind::Ped], |entity| {
                entity.ped().map_or(0, |ped| ped.group)
            })
            .filter(|g| *g != 0))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setGroup",
        lua.create_function(move |_, (id, group): (i64, i64)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&hub)?.set_ped(id, |ped| ped.group = group as u32),
            ))
        })?,
    )?;
    Ok(())
}

/// `task(ped, name, ...)`: an order. The ped must be alive.
pub(super) fn tasks(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    ordering(lua, table, world)?;
    current(lua, table, world)?;
    Ok(())
}

/// A task's argument `i` as a number: 0 when it is not one.
fn argument_number(args: &[Value], i: usize) -> f64 {
    match args.get(i) {
        Some(Value::Integer(n)) => *n as f64,
        Some(Value::Number(n)) => *n,
        _ => 0.0,
    }
}

/// A task's argument `i` as text: empty when it is not text.
fn argument_text(args: &[Value], i: usize) -> String {
    match args.get(i) {
        Some(Value::String(s)) => s.to_string_lossy(),
        _ => String::new(),
    }
}

/// The task named `name` that is about someone, `target` (a player's id or a ped's): fighting
/// them, riding with them or fleeing from them.
fn toward(name: &str, target: u64) -> Option<Task> {
    match name {
        "combat" => Some(Task::Combat { target }),
        "ride" => Some(Task::Ride { player: target }),
        "flee" => Some(Task::Flee { target }),
        _ => None,
    }
}

/// `task(ped, name, ...)`: an order. The ped must be alive.
fn ordering(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "task",
        lua.create_function(
            move |_, (id, name, args): (i64, String, mlua::Variadic<Value>)| {
                let ped = match living_ped(&hub, id) {
                    Ok(ped) => ped,
                    Err(why) => return Ok((false, Some(why))),
                };
                let number = |i: usize| argument_number(&args, i);
                let text = |i: usize| argument_text(&args, i);
                let shared = server(&hub)?;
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
                        // The IK flags' bits as they are (`as u32` keeps the top bit).
                        ik_flags: number(5) as u32 as i32,
                        blend_in_ms: number(6) as u16,
                        blend_out_ms: number(7) as u16,
                    }),
                    "combat" | "ride" | "flee" => toward(&name, number(0) as u64),
                    "turn" => Task::turn(number(0) as f32),
                    "cower" => Some(Task::Cower),
                    "drive" | "driveTo" => match driving::task(&shared, ped, &name, &args) {
                        Ok(task) => task,
                        Err(refusal) => return Ok((false, Some(word(refusal)))),
                    },
                    _ => return Err(mlua::Error::runtime("no such task")),
                };
                let Some(task) = task else {
                    return Ok((false, Some("state")));
                };
                Ok(answer(shared.give_task(ped, task)))
            },
        )?,
    )?;
    Ok(())
}

/// `currentTask(ped)`: what a ped is doing.
fn current(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    // currentTask(ped): its task's name, number and whether it ended; nothing before its first.
    let hub = world.clone();
    set(
        lua,
        table,
        "currentTask",
        lua.create_function(move |_, id: i64| {
            let task = read(&hub, id, &[Kind::Ped], |entity| {
                entity.ped().filter(|ped| ped.task_number != 0).map(|ped| {
                    (
                        ped.task.name(),
                        ped.task_number,
                        ped.flags & ped_flag::TASK_ENDED != 0,
                    )
                })
            })
            .flatten();
            Ok((
                task.map(|(name, _, _)| name),
                task.map(|(_, number, _)| number),
                task.map(|(_, _, ended)| ended),
            ))
        })?,
    )?;
    Ok(())
}

mod driving;
#[cfg(test)]
mod tests;
