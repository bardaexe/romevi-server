// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of the entity classes of the scripting API (`Entity`, `Vehicle`, `Ped`,
//! `Object`, `Pickup`, `Door`, `RelationshipGroup`): primitives the class files of
//! `romevi-script` build on (`P.entities`), and the bridge that fires their hooks from what the
//! server tells and asks the resources.
//!
//! The primitives take and give plain values: ids, numbers, words. What fails because the world
//! says no comes back as `false, word`, the word one of the API's reasons (`gone`, `taken`,
//! `dead`...) or, for a mistake the class file turns into an error, one of `state`, `limit`,
//! `seat` and `busy`. The class files decide what a script sees.
//!
//! The bridge turns each event the server hands the resources (`romevi:entityCreated`,
//! `romevi:pedDamaged`...) into its hook (`Entity.OnCreated`, `Ped.OnDamaged`...), with every
//! entity as a reference `{ id, kind, model }` that stays readable after the entity is gone.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use romevi_script::Runtime;
use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::entity::{
    Body, EntityId, Kind, ObjectDetail, Role, Task, object_flag, ped, ped_flag,
};
use romevi_session::resource::Event;
use serde_json::{Value as Json, json};

use crate::Shared;
use crate::entities::{self, Entity, Orphan, Refusal};

/// The server, while it runs.
pub(super) fn server(world: &Weak<Shared>) -> mlua::Result<Arc<Shared>> {
    world
        .upgrade()
        .ok_or_else(|| mlua::Error::runtime("the server is closing"))
}

/// An id that names a shared entity (not a player).
pub(super) fn entity(id: u64) -> Option<EntityId> {
    (id >= u64::from(romevi_session::entity::ENTITY_BASE))
        .then(|| EntityId::new(id))
        .flatten()
}

/// Turn `bit` of `flags` on or off.
fn flag(flags: &mut u8, bit: u8, on: bool) {
    if on {
        *flags |= bit;
    } else {
        *flags &= !bit;
    }
}

/// A word for a refusal: a reason of the API, or one the class file raises for.
fn word(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Unknown => "gone",
        Refusal::Taken | Refusal::Duplicate => "taken",
        Refusal::Locked => "locked",
        Refusal::Resource => "refused",
        Refusal::Limit => "limit",
        Refusal::Absent => "not-spawned",
        Refusal::TooFar => "too-far",
        Refusal::Seat => "seat",
        Refusal::Busy => "busy",
        Refusal::State => "state",
        Refusal::NotYours => "not-yours",
        Refusal::Bucket => "bucket",
    }
}

pub(super) type Answer = (bool, Option<&'static str>);

/// What a primitive returns for `result`: `true`, or `false` and the refusal's word.
pub(super) fn answer(result: Result<(), Refusal>) -> Answer {
    match result {
        Ok(()) => (true, None),
        Err(refusal) => (false, Some(word(refusal))),
    }
}

const GONE: Answer = (false, Some("gone"));

/// An entity id as Lua gives it.
fn id_of(id: i64) -> Option<EntityId> {
    u64::try_from(id).ok().and_then(entity)
}

/// What an entity is to scripts: `vehicle`, `ped`, `object`, `pickup`, or `door` (doors are
/// the `Door` class's, not entities of the API).
pub(super) fn kind_word(entity: &Entity) -> &'static str {
    match entity.kind {
        Kind::Vehicle => "vehicle",
        Kind::Ped => "ped",
        Kind::Object => match entity.object().map(|object| object.role) {
            Some(Role::Pickup) => "pickup",
            Some(Role::Door) => "door",
            _ => "object",
        },
    }
}

/// A primitive that reads entity `id` of the kinds `kinds` (all when empty).
fn read<T>(
    world: &Weak<Shared>,
    id: i64,
    kinds: &[Kind],
    read: impl FnOnce(&Entity) -> T,
) -> Option<T> {
    let id = id_of(id)?;
    server(world)
        .ok()?
        .with_entity(id, |e| {
            (kinds.is_empty() || kinds.contains(&e.kind)).then(|| read(e))
        })
        .flatten()
}

/// Ped `id`, alive: the refusal for it otherwise.
fn living_ped(world: &Weak<Shared>, id: i64) -> Result<EntityId, &'static str> {
    let ped = id_of(id).ok_or("gone")?;
    match server(world)
        .ok()
        .and_then(|s| s.with_entity(ped, |e| (e.kind, e.dead())))
    {
        Some((Kind::Ped, false)) => Ok(ped),
        Some((Kind::Ped, true)) => Err("dead"),
        _ => Err("gone"),
    }
}

fn set<F>(lua: &Lua, table: &Table, name: &str, function: F) -> mlua::Result<()>
where
    F: mlua::IntoLua,
{
    table.set(name, function.into_lua(lua)?)
}

/// Add `P.entities` to resource `name`'s primitives (server resources only).
pub(super) fn install(name: &str, lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let Ok(p) = romevi_script::primitives(lua) else {
        return Ok(());
    };
    let table = lua.create_table()?;
    common(name, lua, &table, world)?;
    vehicles(lua, &table, world)?;
    peds(name, lua, &table, world)?;
    objects(name, lua, &table, world)?;
    groups(lua, &table, world)?;
    p.set("entities", table)
}

/// Every entity: what it is, where, whose.
fn common(name: &str, lua: &Lua, t: &Table, world: &Weak<Shared>) -> mlua::Result<()> {
    let w = world.clone();
    set(
        lua,
        t,
        "info",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[], |e| (kind_word(e), e.model as i64)).unzip())
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "list",
        lua.create_function(move |lua, ()| {
            let shared = server(&w)?;
            let mut found: Vec<(u64, &'static str, i64)> = {
                let lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
                lobby
                    .entities
                    .all()
                    .map(|e| (u64::from(e.id.get()), kind_word(e), e.model as i64))
                    .filter(|(_, kind, _)| *kind != "door")
                    .collect()
            };
            found.sort_unstable();
            let ids = lua.create_sequence_from(found.iter().map(|(id, _, _)| *id))?;
            let kinds = lua.create_sequence_from(found.iter().map(|(_, kind, _)| *kind))?;
            let models = lua.create_sequence_from(found.iter().map(|(_, _, model)| *model))?;
            Ok((ids, kinds, models))
        })?,
    )?;
    // create(kind, model, x, y, z, heading, respawnMs): the new id, or nil and a word.
    let (w, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        t,
        "create",
        lua.create_function(
            move |_,
                  (kind, model, x, y, z, heading, respawn): (
                String,
                i64,
                f32,
                f32,
                f32,
                f32,
                Option<u64>,
            )| {
                let shared = server(&w)?;
                let (at, model) = ([x, y, z], model as u64);
                let made = match kind.as_str() {
                    "vehicle" => shared.create_vehicle(&resource, model, &Body::at(at, heading)),
                    "ped" => shared.create_ped(&resource, model, at, heading),
                    "object" => shared.create_object(
                        &resource,
                        model,
                        (at, heading),
                        ObjectDetail::new(Role::Prop, 0),
                        None,
                    ),
                    "pickup" => shared.create_object(
                        &resource,
                        model,
                        (at, heading),
                        ObjectDetail::new(Role::Pickup, object_flag::FROZEN),
                        respawn.filter(|ms| *ms > 0).map(Duration::from_millis),
                    ),
                    _ => return Err(mlua::Error::runtime("no such kind of entity")),
                };
                Ok(match made {
                    Ok(id) => (Some(u64::from(id.get())), None),
                    Err(refusal) => (None, Some(word(refusal))),
                })
            },
        )?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "delete",
        lua.create_function(move |_, id: i64| {
            Ok(id_of(id).is_some_and(|id| server(&w).is_ok_and(|s| s.delete_entity(id))))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "position",
        lua.create_function(move |_, id: i64| {
            let at = read(&w, id, &[], Entity::position);
            Ok((at.map(|a| a[0]), at.map(|a| a[1]), at.map(|a| a[2])))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setPosition",
        lua.create_function(move |_, (id, x, y, z): (i64, f32, f32, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&w)?.change_entity(id, |body| body.position = [x, y, z]),
            ))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "heading",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[], |e| e.body.unpack().ok().map(|b| b.heading())).flatten())
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setHeading",
        lua.create_function(move |_, (id, heading): (i64, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&w)?.change_entity(id, |body| body.rotation[2] = heading),
            ))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "velocity",
        lua.create_function(move |_, id: i64| {
            let v = read(&w, id, &[], |e| e.body.unpack().ok().map(|b| b.velocity)).flatten();
            Ok((v.map(|v| v[0]), v.map(|v| v[1]), v.map(|v| v[2])))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setVelocity",
        lua.create_function(move |_, (id, x, y, z): (i64, f32, f32, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(
                server(&w)?.change_entity(id, |body| body.velocity = [x, y, z]),
            ))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "bucket",
        lua.create_function(move |_, id: i64| {
            Ok(id_of(id).and_then(|id| server(&w).ok()?.entity_bucket(id)))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setBucket",
        lua.create_function(move |_, (id, bucket): (i64, u32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&w)?.set_entity_bucket(id, bucket)))
        })?,
    )?;
    // creator(id): 'player' and their id, 'resource' and its name, or nothing.
    let w = world.clone();
    set(
        lua,
        t,
        "creator",
        lua.create_function(move |lua, id: i64| {
            Ok(match read(&w, id, &[], |e| e.origin.clone()) {
                Some(entities::Origin::Player(player)) => {
                    (Some("player"), Value::Integer(player.get() as i64))
                }
                Some(entities::Origin::Resource(name)) => {
                    (Some("resource"), Value::String(lua.create_string(name)?))
                }
                Some(entities::Origin::Street(_)) | None => (None, Value::Nil),
            })
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "simulator",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[], |e| e.simulator.map(|p| p.get())).flatten())
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "street",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[], Entity::ambient).unwrap_or(false))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setLifetime",
        lua.create_function(move |_, (id, mode): (i64, i64)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let mode =
                Orphan::from_code(mode).ok_or_else(|| mlua::Error::runtime("no such lifetime"))?;
            Ok(answer(server(&w)?.set_orphan(id, mode)))
        })?,
    )?;
    Ok(())
}

/// A vehicle's own state.
fn vehicles(lua: &Lua, t: &Table, world: &Weak<Shared>) -> mlua::Result<()> {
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

/// A ped's state, seat and orders.
fn peds(name: &str, lua: &Lua, t: &Table, world: &Weak<Shared>) -> mlua::Result<()> {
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
fn tasks(lua: &Lua, t: &Table, world: &Weak<Shared>) -> mlua::Result<()> {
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

/// Objects, pickups and doors.
fn objects(name: &str, lua: &Lua, t: &Table, world: &Weak<Shared>) -> mlua::Result<()> {
    let w = world.clone();
    set(
        lua,
        t,
        "objectFrozen",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Object], |e| {
                e.object()
                    .is_some_and(|o| o.flags & object_flag::FROZEN != 0)
            })
            .unwrap_or(false))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "setObjectFrozen",
        lua.create_function(move |_, (id, on): (i64, bool)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&w)?.set_object_flag(
                id,
                None,
                object_flag::FROZEN,
                on,
            )))
        })?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "available",
        lua.create_function(move |_, id: i64| {
            Ok(read(&w, id, &[Kind::Object], |e| {
                e.object()
                    .is_some_and(|o| o.role == Role::Pickup && o.flags & object_flag::HIDDEN == 0)
            })
            .unwrap_or(false))
        })?,
    )?;
    let (w, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        t,
        "addDoor",
        lua.create_function(
            move |_, (hash, model, x, y, z): (i64, i64, f32, f32, f32)| {
                Ok(answer(
                    server(&w)?
                        .add_door(&resource, hash as u32, model as u64, [x, y, z])
                        .map(|_| ()),
                ))
            },
        )?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "removeDoor",
        lua.create_function(move |_, hash: i64| Ok(server(&w)?.remove_door(hash as u32)))?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "doorLocked",
        lua.create_function(move |_, hash: i64| Ok(server(&w)?.door_locked(hash as u32)))?,
    )?;
    let w = world.clone();
    set(
        lua,
        t,
        "lockDoor",
        lua.create_function(move |_, (hash, locked): (i64, bool)| {
            Ok(answer(server(&w)?.lock_door(hash as u32, locked)))
        })?,
    )?;
    Ok(())
}

/// Relationship groups and how they feel about each other.
fn groups(lua: &Lua, t: &Table, world: &Weak<Shared>) -> mlua::Result<()> {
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
            let relations = shared.relations.lock().unwrap_or_else(|e| e.into_inner());
            Ok(relations.groups.get(&(hash as u32)).cloned())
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

/// Fires the entity hooks from the events the server hands the resources. It remembers what each
/// entity was, so a hook about an entity that is gone still says what it was.
#[derive(Default)]
pub(crate) struct EntityHooks {
    known: HashMap<u64, (&'static str, i64)>,
}

/// The kind words entities have, as `&'static str`.
fn static_kind(kind: &str) -> Option<&'static str> {
    ["vehicle", "ped", "object", "pickup", "door"]
        .into_iter()
        .find(|known| *known == kind)
}

impl EntityHooks {
    /// What entity `id` is: from the registry while it is there, else as remembered.
    fn what(&mut self, shared: Option<&Shared>, id: u64) -> Option<(&'static str, i64)> {
        let now = entity(id)
            .and_then(|entity| shared?.with_entity(entity, |e| (kind_word(e), e.model as i64)));
        if let Some(now) = now {
            self.known.insert(id, now);
            return Some(now);
        }
        self.known.get(&id).copied()
    }

    /// An entity as a hook's argument: `{ id, kind, model }`; nil for none, and for a door.
    fn reference(&mut self, shared: Option<&Shared>, id: Option<u64>) -> Option<Json> {
        let id = id.filter(|id| *id != 0)?;
        match self.what(shared, id) {
            Some(("door", _)) => None,
            Some((kind, model)) => Some(json!({"id": id, "kind": kind, "model": model})),
            None => Some(json!({"id": id})),
        }
    }

    /// A player's id or an entity's, as a hook's argument: the id, or an entity's reference.
    fn someone(&mut self, shared: Option<&Shared>, id: Option<u64>) -> Json {
        match id.filter(|id| *id != 0) {
            Some(id) if entity(id).is_some() => {
                self.reference(shared, Some(id)).unwrap_or(Json::Null)
            }
            Some(id) => json!(id),
            None => Json::Null,
        }
    }

    /// The hook an event is told to, and its arguments; none when it has none or it is about a
    /// door. Keeps what it learns of entities.
    fn translate(
        &mut self,
        shared: Option<&Shared>,
        event: &Event,
        source: u64,
    ) -> Option<(&'static str, Vec<Json>)> {
        let body = event.args.first()?;
        let number = |field: &str| body.get(field).and_then(Json::as_u64);
        let field = |field: &str| body.get(field).cloned().unwrap_or(Json::Null);
        let player = if source == 0 {
            Json::Null
        } else {
            json!(source)
        };
        let told = match event.name.as_str() {
            "romevi:entityCreated" => {
                let id = number("entity")?;
                if let Some(kind) = body
                    .get("kind")
                    .and_then(Json::as_str)
                    .and_then(static_kind)
                {
                    let model = body.get("model").and_then(Json::as_i64).unwrap_or(0);
                    self.known.entry(id).or_insert((kind, model));
                }
                let entity = self.reference(shared, Some(id))?;
                let creator = match body.get("creator") {
                    Some(Json::Number(player)) => json!(player),
                    Some(Json::String(name)) => json!(name),
                    _ => Json::Null,
                };
                ("Entity.OnCreated", vec![entity, creator])
            }
            "romevi:entityRemoved" => {
                let id = number("entity")?;
                let entity = self.reference(None, Some(id));
                self.known.remove(&id);
                ("Entity.OnRemoved", vec![entity?, field("reason")])
            }
            "romevi:entitySimulatorChanged" => (
                "Entity.OnSimulatorChanged",
                vec![
                    self.reference(shared, number("entity"))?,
                    field("simulator"),
                    field("previous"),
                ],
            ),
            "romevi:vehicleProposed" => (
                "Vehicle.OnProposed",
                vec![
                    player,
                    json!({"model": field("model"), "position": field("position"), "heading": field("heading")}),
                ],
            ),
            "romevi:enteringVehicle" => (
                "Vehicle.OnEntering",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    player,
                    field("seat"),
                ],
            ),
            "romevi:enteredVehicle" => (
                "Vehicle.OnEntered",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    player,
                    field("seat"),
                    field("from"),
                ],
            ),
            "romevi:leftVehicle" => (
                "Vehicle.OnLeft",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    player,
                    field("seat"),
                ],
            ),
            "romevi:pedLeftVehicle" => (
                "Vehicle.OnPedLeft",
                vec![
                    self.reference(shared, number("vehicle"))?,
                    self.reference(shared, number("ped"))?,
                    field("seat"),
                ],
            ),
            "romevi:vehicleDestroyed" => (
                "Vehicle.OnDestroyed",
                vec![self.reference(shared, number("vehicle"))?],
            ),
            "romevi:pedDamaged" => {
                let ped = self.reference(shared, number("ped"))?;
                let attacker = self.someone(shared, number("attacker"));
                let hit = json!({
                    "attacker": attacker,
                    "weapon": field("weapon"),
                    "damage": field("damage"),
                    "health": field("health"),
                    "bone": field("bone"),
                    "part": field("part"),
                });
                ("Ped.OnDamaged", vec![ped, hit])
            }
            "romevi:pedDied" => {
                let ped = self.reference(shared, number("ped"))?;
                let killer = self.someone(shared, number("killer"));
                let death = json!({
                    "killer": killer,
                    "weapon": field("weapon"),
                    "bone": field("bone"),
                    "part": field("part"),
                });
                ("Ped.OnDied", vec![ped, death])
            }
            "romevi:pedTaskEnded" => (
                "Ped.OnTaskEnded",
                vec![
                    self.reference(shared, number("ped"))?,
                    field("task"),
                    field("number"),
                ],
            ),
            "romevi:pickingUp" => (
                "Pickup.OnPickingUp",
                vec![self.reference(shared, number("pickup"))?, player],
            ),
            "romevi:pickupCollected" => (
                "Pickup.OnCollected",
                vec![self.reference(shared, number("pickup"))?, player],
            ),
            "romevi:pickupRespawned" => (
                "Pickup.OnRespawned",
                vec![self.reference(shared, number("pickup"))?],
            ),
            _ => return None,
        };
        Some(told)
    }

    /// The server told the resources `event` (with `source` the player concerned): fire its
    /// hook.
    pub(crate) fn told(
        &mut self,
        runtime: &mut Runtime,
        shared: Option<&Shared>,
        event: &Event,
        source: u64,
    ) {
        if let Some((hook, args)) = self.translate(shared, event, source)
            && runtime.listens_to(hook)
        {
            runtime.fire(hook, &args);
        }
    }

    /// The server asks the resources about `event` (a hook that asks): whether it is allowed.
    pub(crate) fn asked(
        &mut self,
        runtime: &mut Runtime,
        shared: Option<&Shared>,
        event: &Event,
        source: u64,
    ) -> bool {
        match self.translate(shared, event, source) {
            Some((hook, args)) if runtime.listens_to(hook) => runtime.fire(hook, &args),
            _ => true,
        }
    }
}
