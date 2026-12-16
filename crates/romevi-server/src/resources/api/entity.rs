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
use romevi_session::entity::{Body, EntityId, Kind, ObjectDetail, Role, object_flag};

use super::door::doors;
use super::object::objects;
use super::ped::peds;
use super::pickup::pickups;
use super::relationshipgroup::groups;
use super::vehicle::vehicles;
use crate::app::Hub;
use crate::world::entities::{self, Entity, Orphan, Refusal};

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
        Refusal::State => "state",
        Refusal::NotYours => "not-yours",
        Refusal::Bucket => "bucket",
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
        .with_entity(id, |e| {
            (kinds.is_empty() || kinds.contains(&e.kind)).then(|| read(e))
        })
        .flatten()
}

/// Ped `id`, alive: the refusal for it otherwise.
pub(super) fn living_ped(world: &Weak<Hub>, id: i64) -> Result<EntityId, &'static str> {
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
pub(super) fn common(name: &str, lua: &Lua, t: &Table, world: &Weak<Hub>) -> mlua::Result<()> {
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

#[cfg(test)]
mod tests;
