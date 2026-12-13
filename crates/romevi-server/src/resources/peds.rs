//! The script API for shared peds (phase 4): peds a resource creates, their health, weapon,
//! relationship group and tasks. Each call goes to the server's registry through `crate::npcs`;
//! documented in `docs/HOSTING.md`, "Peds and objects".
//!
//! Names and arguments follow FiveM's where one exists; arguments FiveM takes and the server has
//! no use for (`isNetwork`, blend speeds, timeouts) are accepted and ignored. A ped is named by
//! its entity id; a player by their id (`GetPlayerPed(id)` is `id`), so a task's target is
//! either. Of the calls on a ped, those the server can do for a player take a player's id too:
//! health and its maximum, the weapon in hand, giving a weapon and armour (the last two are
//! orders to the player's game, `crate::referee`). The rest say a player's id is not theirs.

use std::sync::Weak;

use romevi_script::mlua::{self, Function, Lua, Value};
use romevi_session::entity::{EntityId, Kind, PedDetail, Task, ped, ped_flag};
use romevi_session::resource::Event;
use romevi_session::{DRIVER, PlayerId};

use crate::Shared;
use crate::entities::Refusal;

use super::vehicles::{entity, failure, server};

/// The order that gives a player's game's own character a weapon (`[weapon]`), and its armour
/// (`[amount]`): `crate::referee`.
const GIVE_WEAPON: &str = "romevi:giveWeapon";
const ARMOUR: &str = "romevi:armour";

/// A hash as scripts write it: FiveM's signed 32 bits, or the unsigned value.
fn hash(value: i64) -> u32 {
    value as u32
}

/// `id` as a player on the server, when it is a player's id (not an entity's).
fn player(world: &Weak<Shared>, id: u64) -> Option<PlayerId> {
    if entity(id).is_some() {
        return None;
    }
    let player = PlayerId::new(id);
    server(world).ok()?.player_state(player).map(|_| player)
}

/// `id` as a shared ped, or the error a script sees from `call`: a player's id is named as one.
fn ped_id(world: &Weak<Shared>, call: &str, id: u64) -> mlua::Result<EntityId> {
    entity(id)
        .filter(|id| {
            server(world)
                .ok()
                .and_then(|s| s.with_entity(*id, |e| e.kind))
                == Some(Kind::Ped)
        })
        .ok_or_else(|| {
            mlua::Error::runtime(if player(world, id).is_some() {
                format!(
                    "{call}: {id} is a player's id, and {call} takes a shared ped's (CreatePed); \
                     for a player, do it in their game with an in-game function"
                )
            } else {
                format!("{call}: {id} is not a shared ped")
            })
        })
}

/// Order player `player`'s game to do `name` to its own character.
fn order(
    world: &Weak<Shared>,
    call: &str,
    player: PlayerId,
    name: &str,
    arg: serde_json::Value,
) -> mlua::Result<()> {
    let event = Event::new(name, vec![arg]).map_err(mlua::Error::external)?;
    server(world)?
        .order_player(player, &event)
        .map_err(|why| mlua::Error::runtime(format!("{call}: {why}")))
}

/// Read ped `id`'s detail.
fn read<T>(world: &Weak<Shared>, id: u64, read: impl FnOnce(&PedDetail) -> T) -> Option<T> {
    let id = entity(id)?;
    server(world).ok()?.with_entity(id, |e| e.ped().map(read))?
}

/// Install the ped functions (after `vehicles::install`, whose seat functions they extend to
/// peds).
pub(super) fn install(name: &str, lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    creation(name, lua, world)?;
    health(lua, world)?;
    weapons(lua, world)?;
    relationships(lua, world)?;
    tasks(lua, world)?;
    seats(lua, world)?;
    Ok(())
}

fn creation(name: &str, lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let resource = name.to_owned();
    let w = world.clone();
    globals.set(
        "CreatePed",
        lua.create_function(
            move |_,
                  (_kind, model, x, y, z, heading): (
                Option<i64>,
                Value,
                f32,
                f32,
                f32,
                Option<f32>,
            )| {
                let model = super::vehicles::model("CreatePed", &model)?;
                let id = server(&w)?
                    .create_ped(&resource, model, [x, y, z], heading.unwrap_or(0.0))
                    .map_err(failure)?;
                Ok(id.get())
            },
        )?,
    )?;
    let resource = name.to_owned();
    let w = world.clone();
    globals.set(
        "CreatePedInsideVehicle",
        lua.create_function(
            move |_, (vehicle, _kind, model, seat): (u64, Option<i64>, Value, Option<i8>)| {
                let model = super::vehicles::model("CreatePedInsideVehicle", &model)?;
                let vehicle = entity(vehicle).ok_or_else(|| failure(Refusal::Unknown))?;
                let shared = server(&w)?;
                let at = shared
                    .with_entity(vehicle, |e| (e.kind == Kind::Vehicle).then(|| e.position()))
                    .flatten()
                    .ok_or_else(|| failure(Refusal::Unknown))?;
                let id = shared
                    .create_ped(&resource, model, at, 0.0)
                    .map_err(failure)?;
                if let Err(refusal) = shared.put_ped_in_vehicle(id, vehicle, seat.unwrap_or(DRIVER))
                {
                    shared.delete_entity(id);
                    return Err(failure(refusal));
                }
                Ok(id.get())
            },
        )?,
    )?;
    let w = world.clone();
    globals.set(
        "GetAllPeds",
        lua.create_function(move |_, ()| {
            Ok(server(&w)?
                .entities_of(Kind::Ped)
                .into_iter()
                .map(EntityId::get)
                .collect::<Vec<_>>())
        })?,
    )?;
    Ok(())
}

fn health(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let w = world.clone();
    let player_health: Function = globals.get("GetPlayerHealth")?;
    globals.set(
        "GetEntityHealth",
        lua.create_function(move |_, id: u64| match entity(id) {
            Some(id) => Ok(Value::Number(
                server(&w)?
                    .with_entity(id, |e| f64::from(e.health().0))
                    .unwrap_or(0.0),
            )),
            None => player_health.call(id),
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetEntityMaxHealth",
        lua.create_function(move |_, id: u64| match player(&w, id) {
            Some(player) => Ok(server(&w)?
                .player_state(player)
                .map_or(0, |state| state.max_health.round() as i64)),
            None => Ok(read(&w, id, |ped| i64::from(ped.max_health)).unwrap_or(0)),
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetEntityHealth",
        lua.create_function(move |_, (id, health): (u64, f32)| {
            if let Some(player) = player(&w, id) {
                return server(&w)?
                    .set_player_health(player, health)
                    .map_err(|why| mlua::Error::runtime(format!("SetEntityHealth: {why}")));
            }
            let id = ped_id(&w, "SetEntityHealth", id)?;
            server(&w)?.set_ped_health(id, health).map_err(failure)
        })?,
    )?;
    // A player's health: the server's word, ordered to the games (`crate::referee`).
    let w = world.clone();
    globals.set(
        "SetPlayerHealth",
        lua.create_function(move |_, (player, health): (u64, f32)| {
            server(&w)?
                .set_player_health(romevi_session::PlayerId::new(player), health)
                .map_err(|why| mlua::Error::runtime(format!("SetPlayerHealth: {why}")))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetPedMaxHealth",
        lua.create_function(move |_, (id, max): (u64, f32)| {
            let id = ped_id(&w, "SetPedMaxHealth", id)?;
            if !max.is_finite() || max < 1.0 {
                return Err(failure(Refusal::State));
            }
            let max = max.min(ped::MAX_HEALTH) as u16;
            server(&w)?
                .set_ped(id, |ped| ped.max_health = max)
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetPedArmour",
        lua.create_function(move |_, id: u64| {
            if player(&w, id).is_some() {
                return Err(mlua::Error::runtime(format!(
                    "GetPedArmour: {id} is a player's id, and the server does not keep players' \
                     armour; read it in their game (GET_PED_ARMOUR in an in-game function)"
                )));
            }
            let Some(id) = entity(id) else { return Ok(0) };
            Ok(server(&w)?
                .with_entity(id, |e| {
                    if e.kind == Kind::Ped {
                        i64::from(e.body.body)
                    } else {
                        0
                    }
                })
                .unwrap_or(0))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetPedArmour",
        lua.create_function(move |_, (id, armour): (u64, f32)| {
            if let Some(player) = player(&w, id) {
                if !armour.is_finite() {
                    return Err(failure(Refusal::State));
                }
                let armour = armour.clamp(0.0, 1000.0).round() as i64;
                return order(&w, "SetPedArmour", player, ARMOUR, armour.into());
            }
            let id = ped_id(&w, "SetPedArmour", id)?;
            server(&w)?.set_ped_armour(id, armour).map_err(failure)
        })?,
    )?;
    for name in ["IsPedDeadOrDying", "IsEntityDead"] {
        let w = world.clone();
        let player_dead: Function = globals.get("IsPlayerDead")?;
        globals.set(
            name,
            lua.create_function(move |_, id: u64| match entity(id) {
                Some(id) => Ok(server(&w)?.with_entity(id, |e| e.dead()).unwrap_or(false)),
                None => player_dead.call(id),
            })?,
        )?;
    }
    let w = world.clone();
    globals.set(
        "SetEntityInvincible",
        lua.create_function(move |_, (id, on): (u64, bool)| {
            let id = ped_id(&w, "SetEntityInvincible", id)?;
            server(&w)?
                .set_ped(id, |ped| flag(&mut ped.flags, ped_flag::INVINCIBLE, on))
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetEntityInvincible",
        lua.create_function(move |_, id: u64| {
            Ok(read(&w, id, |ped| ped.flags & ped_flag::INVINCIBLE != 0).unwrap_or(false))
        })?,
    )?;
    Ok(())
}

pub(super) fn flag(flags: &mut u8, bit: u8, on: bool) {
    if on {
        *flags |= bit;
    } else {
        *flags &= !bit;
    }
}

fn weapons(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let w = world.clone();
    globals.set(
        "GiveWeaponToPed",
        lua.create_function(move |_, (id, weapon): (u64, i64)| {
            if let Some(player) = player(&w, id) {
                return order(
                    &w,
                    "GiveWeaponToPed",
                    player,
                    GIVE_WEAPON,
                    hash(weapon).into(),
                );
            }
            let id = ped_id(&w, "GiveWeaponToPed", id)?;
            server(&w)?
                .set_ped(id, |ped| ped.weapon = hash(weapon))
                .map_err(failure)
        })?,
    )?;
    for name in ["RemoveAllPedWeapons", "RemoveWeaponFromPed"] {
        let w = world.clone();
        globals.set(
            name,
            lua.create_function(move |_, (id, weapon): (u64, Option<i64>)| {
                let id = ped_id(&w, name, id)?;
                server(&w)?
                    .set_ped(id, |ped| {
                        if weapon.is_none_or(|weapon| hash(weapon) == ped.weapon) {
                            ped.weapon = 0;
                        }
                    })
                    .map_err(failure)
            })?,
        )?;
    }
    let w = world.clone();
    globals.set(
        "GetSelectedPedWeapon",
        lua.create_function(move |_, id: u64| match player(&w, id) {
            Some(player) => Ok(server(&w)?
                .player_state(player)
                .map_or(0, |state| i64::from(state.weapon))),
            None => Ok(read(&w, id, |ped| i64::from(ped.weapon)).unwrap_or(0)),
        })?,
    )?;
    Ok(())
}

fn relationships(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let w = world.clone();
    globals.set(
        "AddRelationshipGroup",
        lua.create_function(move |_, name: String| {
            let hash = server(&w)?.add_group(&name).map_err(failure)?;
            Ok((true, i64::from(hash)))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetRelationshipBetweenGroups",
        lua.create_function(move |_, (relation, group, other): (i64, i64, i64)| {
            let relation = u8::try_from(relation).map_err(|_| failure(Refusal::State))?;
            server(&w)?
                .set_relationship(Some(relation), hash(group), hash(other))
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "ClearRelationshipBetweenGroups",
        lua.create_function(move |_, (_relation, group, other): (i64, i64, i64)| {
            server(&w)?
                .set_relationship(None, hash(group), hash(other))
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetRelationshipBetweenGroups",
        lua.create_function(move |_, (group, other): (i64, i64)| {
            Ok(server(&w)?
                .relationship(hash(group), hash(other))
                .map_or(255, i64::from))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetPedRelationshipGroupHash",
        lua.create_function(move |_, (id, group): (u64, i64)| {
            let id = ped_id(&w, "SetPedRelationshipGroupHash", id)?;
            server(&w)?
                .set_ped(id, |ped| ped.group = hash(group))
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetPedRelationshipGroupHash",
        lua.create_function(move |_, id: u64| {
            Ok(read(&w, id, |ped| i64::from(ped.group)).unwrap_or(0))
        })?,
    )?;
    Ok(())
}

/// Give `id` a task, as script call `call`.
fn task(world: &Weak<Shared>, call: &str, id: u64, task: Option<Task>) -> mlua::Result<()> {
    let id = ped_id(world, call, id)?;
    let task = task.ok_or_else(|| failure(Refusal::State))?;
    server(world)?.give_task(id, task).map_err(failure)
}

/// A task's target: a player's id or a shared entity's.
fn target(id: u64) -> mlua::Result<u64> {
    if id == 0 {
        Err(mlua::Error::runtime("no target"))
    } else {
        Ok(id)
    }
}

fn tasks(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    for name in [
        "ClearPedTasks",
        "ClearPedTasksImmediately",
        "ClearPedSecondaryTask",
        "TaskStandStill",
    ] {
        let w = world.clone();
        globals.set(
            name,
            lua.create_function(move |_, (id, _time): (u64, Option<i64>)| {
                task(&w, name, id, Some(Task::Stand))
            })?,
        )?;
    }
    let w = world.clone();
    globals.set(
        "TaskWanderStandard",
        lua.create_function(move |_, (id, _a, _b): (u64, Option<f32>, Option<i64>)| {
            task(&w, "TaskWanderStandard", id, Some(Task::Wander))
        })?,
    )?;
    for name in [
        "TaskGoStraightToCoord",
        "TaskGoToCoordAnyMeans",
        "TaskFollowNavMeshToCoord",
    ] {
        let w = world.clone();
        globals.set(
            name,
            lua.create_function(
                move |_, (id, x, y, z, speed): (u64, f32, f32, f32, Option<f32>)| {
                    task(&w, name, id, Task::go_to([x, y, z], speed.unwrap_or(1.0)))
                },
            )?,
        )?;
    }
    let w = world.clone();
    globals.set(
        "TaskGoToEntity",
        lua.create_function(
            move |_,
                  (id, other, _duration, distance, speed): (
                u64,
                u64,
                Option<i64>,
                Option<f32>,
                Option<f32>,
            )| {
                let offset = [0.0, -distance.unwrap_or(1.0), 0.0];
                task(
                    &w,
                    "TaskGoToEntity",
                    id,
                    Task::follow(target(other)?, offset, speed.unwrap_or(1.0)),
                )
            },
        )?,
    )?;
    let w = world.clone();
    globals.set(
        "TaskFollowToOffsetOfEntity",
        lua.create_function(
            move |_, (id, other, x, y, z, speed): (u64, u64, f32, f32, f32, Option<f32>)| {
                task(
                    &w,
                    "TaskFollowToOffsetOfEntity",
                    id,
                    Task::follow(target(other)?, [x, y, z], speed.unwrap_or(1.0)),
                )
            },
        )?,
    )?;
    let w = world.clone();
    globals.set(
        "TaskEnterVehicle",
        lua.create_function(
            move |_, (id, vehicle, _timeout, seat): (u64, u64, Option<i64>, Option<i8>)| {
                let vehicle = entity(vehicle).ok_or_else(|| failure(Refusal::Unknown))?;
                task(
                    &w,
                    "TaskEnterVehicle",
                    id,
                    Some(Task::EnterVehicle {
                        vehicle,
                        seat: seat.unwrap_or(DRIVER),
                    }),
                )
            },
        )?,
    )?;
    type Animation = (
        u64,
        String,
        String,
        Option<f32>,
        Option<f32>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
    );
    let w = world.clone();
    globals.set(
        "TaskPlayAnim",
        lua.create_function(
            move |_,
                  (id, dictionary, name, _blend_in, _blend_out, duration, flags, ai_flags): Animation| {
                let duration = i32::try_from(duration.unwrap_or(-1)).unwrap_or(-1);
                // The game's two flag sets, as they are: nothing translates another game's.
                let flags = i32::try_from(flags.unwrap_or(0)).unwrap_or(0);
                let ai_flags = i32::try_from(ai_flags.unwrap_or(0)).unwrap_or(0);
                task(
                    &w,
                    "TaskPlayAnim",
                    id,
                    Some(Task::Animation {
                        dictionary,
                        name,
                        flags,
                        duration,
                        ai_flags,
                    }),
                )
            },
        )?,
    )?;
    let w = world.clone();
    globals.set(
        "TaskCombatPed",
        lua.create_function(move |_, (id, other): (u64, u64)| {
            task(
                &w,
                "TaskCombatPed",
                id,
                Some(Task::Combat {
                    target: target(other)?,
                }),
            )
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetPedTask",
        lua.create_function(move |_, id: u64| {
            let task = read(&w, id, |ped| {
                (
                    ped.task.name(),
                    ped.task_number,
                    ped.flags & ped_flag::TASK_ENDED != 0,
                )
            });
            Ok((task.map(|t| t.0), task.map(|t| t.1), task.map(|t| t.2)))
        })?,
    )?;
    Ok(())
}

/// Seats and vehicles for peds: the players' versions (`vehicles.rs`) for a player's id.
fn seats(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let w = world.clone();
    let for_player: Function = globals.get("SetPedIntoVehicle")?;
    globals.set(
        "SetPedIntoVehicle",
        lua.create_function(move |_, (id, vehicle, seat): (u64, u64, Option<i8>)| {
            match entity(id) {
                Some(_) => {
                    let ped = ped_id(&w, "SetPedIntoVehicle", id)?;
                    let vehicle = entity(vehicle).ok_or_else(|| failure(Refusal::Unknown))?;
                    server(&w)?
                        .put_ped_in_vehicle(ped, vehicle, seat.unwrap_or(DRIVER))
                        .map_err(failure)
                }
                None => for_player.call((id, vehicle, seat)),
            }
        })?,
    )?;
    let w = world.clone();
    let for_player: Function = globals.get("TaskLeaveVehicle")?;
    globals.set(
        "TaskLeaveVehicle",
        lua.create_function(
            move |_, (id, vehicle, flags): (u64, u64, Option<i64>)| match entity(id) {
                Some(_) => {
                    let vehicle = entity(vehicle).ok_or_else(|| failure(Refusal::Unknown))?;
                    task(
                        &w,
                        "TaskLeaveVehicle",
                        id,
                        Some(Task::LeaveVehicle { vehicle }),
                    )?;
                    Ok(true)
                }
                None => for_player.call((id, vehicle, flags)),
            },
        )?,
    )?;
    Ok(())
}
