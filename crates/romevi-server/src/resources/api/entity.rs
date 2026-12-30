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

use std::sync::{Arc, Weak};
use std::time::Duration;

use romevi_script::mlua::{self, Lua, Table, Value};
use romevi_session::entity::{Body, EntityId, Kind, ObjectDetail, Role, Take, object_flag, take};

use super::door::doors;
use super::object::objects;
use super::ped::peds;
use super::pickup::pickups;
use super::relationshipgroup::groups;
use super::vehicle::vehicles;
use crate::app::Hub;
use crate::world::entities::{self, Entity, Orphan, Refusal};

pub(in crate::resources) mod data;

/// The server, while it runs.
pub(in crate::resources) fn server(world: &Weak<Hub>) -> mlua::Result<Arc<Hub>> {
    world
        .upgrade()
        .ok_or_else(|| mlua::Error::runtime("the server is closing"))
}

/// An id that names a shared entity (not a player).
pub(in crate::resources) fn entity(id: u64) -> Option<EntityId> {
    (id >= u64::from(romevi_session::entity::ENTITY_BASE))
        .then(|| EntityId::new(id))
        .flatten()
}

/// Turn `bit` of `flags` on or off.
pub(super) fn flag(flags: &mut u8, bit: u8, on: bool) {
    if on {
        *flags |= bit;
    } else {
        *flags &= !bit;
    }
}

/// A word for a refusal: a reason of the API, or one the class file raises for.
pub(super) fn word(refusal: Refusal) -> &'static str {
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
        // Only what a game proposes is refused as driverless or of an unknown model; a resource
        // never is.
        Refusal::State | Refusal::Driverless | Refusal::Model => "state",
        Refusal::NotYours => "not-yours",
        Refusal::Bucket => "bucket",
        Refusal::EngineLocked => "engine-locked",
        Refusal::Destroyed => "destroyed",
        Refusal::Attached => "attached",
        Refusal::InVehicle => "in-vehicle",
        Refusal::NotDriving => "not-driving",
    }
}

pub(in crate::resources) type Answer = (bool, Option<&'static str>);

/// What a primitive returns for `result`: `true`, or `false` and the refusal's word.
pub(in crate::resources) fn answer(result: Result<(), Refusal>) -> Answer {
    match result {
        Ok(()) => (true, None),
        Err(refusal) => (false, Some(word(refusal))),
    }
}

pub(super) const GONE: Answer = (false, Some("gone"));

/// An entity id as Lua gives it.
pub(super) fn id_of(id: i64) -> Option<EntityId> {
    u64::try_from(id).ok().and_then(entity)
}

/// What an entity is to scripts: `vehicle`, `ped`, `object`, `pickup`, or `door` (doors are
/// the `Door` class's, not entities of the API).
pub(in crate::resources) fn kind_word(entity: &Entity) -> &'static str {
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
pub(super) fn read<T>(
    world: &Weak<Hub>,
    id: i64,
    kinds: &[Kind],
    read: impl FnOnce(&Entity) -> T,
) -> Option<T> {
    let id = id_of(id)?;
    server(world)
        .ok()?
        .with_entity(id, |entity| {
            (kinds.is_empty() || kinds.contains(&entity.kind)).then(|| read(entity))
        })
        .flatten()
}

/// Ped `id`, alive: the refusal for it otherwise.
pub(super) fn living_ped(world: &Weak<Hub>, id: i64) -> Result<EntityId, &'static str> {
    let ped = id_of(id).ok_or("gone")?;
    match server(world)
        .ok()
        .and_then(|server| server.with_entity(ped, |entity| (entity.kind, entity.dead())))
    {
        Some((Kind::Ped, false)) => Ok(ped),
        Some((Kind::Ped, true)) => Err("dead"),
        _ => Err("gone"),
    }
}

pub(super) fn set<F>(lua: &Lua, table: &Table, name: &str, function: F) -> mlua::Result<()>
where
    F: mlua::IntoLua,
{
    table.set(name, function.into_lua(lua)?)
}

/// Add `P.entities` to resource `name`'s primitives (server resources only).
pub(in crate::resources) fn install(name: &str, lua: &Lua, world: &Weak<Hub>) -> mlua::Result<()> {
    let Ok(p) = romevi_script::primitives(lua) else {
        return Ok(());
    };
    let table = lua.create_table()?;
    common(name, lua, &table, world)?;
    vehicles(lua, &table, world)?;
    peds(name, lua, &table, world)?;
    objects(lua, &table, world)?;
    pickups(lua, &table, world)?;
    doors(name, lua, &table, world)?;
    groups(lua, &table, world)?;
    p.set("entities", table)
}

/// Every entity: what it is, where, whose.
pub(super) fn common(name: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    listing(lua, table, world)?;
    creation(name, lua, table, world)?;
    placement(lua, table, world)?;
    turning(lua, table, world)?;
    motion_and_bucket(lua, table, world)?;
    belonging(lua, table, world)?;
    Ok(())
}

/// What an entity is, and every entity there is.
fn listing(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "info",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[], |entity| {
                (kind_word(entity), entity.model as i64)
            })
            .unzip())
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "list",
        lua.create_function(move |lua, ()| {
            let shared = server(&hub)?;
            let mut found: Vec<(u64, &'static str, i64)> = {
                let lobby = shared
                    .lobby
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                lobby
                    .entities
                    .all()
                    .map(|entity| {
                        (
                            u64::from(entity.id.get()),
                            kind_word(entity),
                            entity.model as i64,
                        )
                    })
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
    Ok(())
}

/// Entities made and removed by resource `name`.
fn creation(name: &str, lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    // create(kind, model, x, y, z, heading, respawnMs): the new id, or nil and a word.
    let (hub, resource) = (world.clone(), name.to_owned());
    set(
        lua,
        table,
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
                let shared = server(&hub)?;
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
    let hub = world.clone();
    set(
        lua,
        table,
        "delete",
        lua.create_function(move |_, id: i64| {
            Ok(id_of(id)
                .is_some_and(|id| server(&hub).is_ok_and(|server| server.delete_entity(id))))
        })?,
    )?;
    Ok(())
}

/// Where an entity is.
fn placement(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "position",
        lua.create_function(move |_, id: i64| {
            let at = read(&hub, id, &[], Entity::position);
            Ok((at.map(|at| at[0]), at.map(|at| at[1]), at.map(|at| at[2])))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setPosition",
        lua.create_function(move |_, (id, x, y, z): (i64, f32, f32, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.place_entity(id, [x, y, z])))
        })?,
    )?;
    Ok(())
}

/// Which way an entity faces: its heading alone, or its whole rotation (pitch, roll and the
/// heading, in degrees, as the game's rotation order 2 has them).
fn turning(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "heading",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[], |entity| {
                entity.body.unpack().ok().map(|body| body.heading())
            })
            .flatten())
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setHeading",
        lua.create_function(move |_, (id, heading): (i64, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.change_entity(
                id,
                Take::parts(take::HEADING),
                |body| {
                    body.rotation[2] = heading;
                },
            )))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "rotation",
        lua.create_function(move |_, id: i64| {
            let rotation = read(&hub, id, &[], |entity| {
                entity.body.unpack().ok().map(|body| body.rotation)
            })
            .flatten();
            Ok((
                rotation.map(|rotation| rotation[0]),
                rotation.map(|rotation| rotation[1]),
                rotation.map(|rotation| rotation[2]),
            ))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setRotation",
        lua.create_function(move |_, (id, pitch, roll, yaw): (i64, f32, f32, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let turn = Take::parts(take::HEADING | take::TILT);
            Ok(answer(server(&hub)?.change_entity(id, turn, |body| {
                body.rotation = [pitch, roll, yaw];
            })))
        })?,
    )?;
    Ok(())
}

/// How an entity moves, and its routing bucket.
fn motion_and_bucket(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    let hub = world.clone();
    set(
        lua,
        table,
        "velocity",
        lua.create_function(move |_, id: i64| {
            let velocity = read(&hub, id, &[], |entity| {
                entity.body.unpack().ok().map(|body| body.velocity)
            })
            .flatten();
            Ok((
                velocity.map(|velocity| velocity[0]),
                velocity.map(|velocity| velocity[1]),
                velocity.map(|velocity| velocity[2]),
            ))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setVelocity",
        lua.create_function(move |_, (id, x, y, z): (i64, f32, f32, f32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.change_entity(
                id,
                Take::parts(take::VELOCITY),
                |body| {
                    body.velocity = [x, y, z];
                },
            )))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "bucket",
        lua.create_function(move |_, id: i64| {
            Ok(id_of(id).and_then(|id| server(&hub).ok()?.entity_bucket(id)))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setBucket",
        lua.create_function(move |_, (id, bucket): (i64, u32)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            Ok(answer(server(&hub)?.set_entity_bucket(id, bucket)))
        })?,
    )?;
    Ok(())
}

/// Whose an entity is: its creator, who simulates it, whether it is the streets', and how long it stays.
fn belonging(lua: &Lua, table: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
    // creator(id): 'player' and their id, 'resource' and its name, or nothing.
    let hub = world.clone();
    set(
        lua,
        table,
        "creator",
        lua.create_function(move |lua, id: i64| {
            Ok(match read(&hub, id, &[], |entity| entity.origin.clone()) {
                Some(entities::Origin::Player(player)) => {
                    (Some("player"), Value::Integer(player.get() as i64))
                }
                Some(entities::Origin::Resource(name)) => {
                    (Some("resource"), Value::String(lua.create_string(name)?))
                }
                Some(entities::Origin::Street(_) | entities::Origin::Event { .. }) | None => {
                    (None, Value::Nil)
                }
            })
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "simulator",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[], |entity| {
                entity.simulator.map(|player| player.get())
            })
            .flatten())
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "street",
        lua.create_function(move |_, id: i64| {
            Ok(read(&hub, id, &[], Entity::ambient).unwrap_or(false))
        })?,
    )?;
    let hub = world.clone();
    set(
        lua,
        table,
        "setLifetime",
        lua.create_function(move |_, (id, mode): (i64, i64)| {
            let Some(id) = id_of(id) else { return Ok(GONE) };
            let mode =
                Orphan::from_code(mode).ok_or_else(|| mlua::Error::runtime("no such lifetime"))?;
            Ok(answer(server(&hub)?.set_orphan(id, mode)))
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
