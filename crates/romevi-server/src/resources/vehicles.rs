//! The script API for shared entities (phase 2): vehicles a resource creates, deletes, reads and
//! changes, seats it gives, and who simulates what. The calls that name any entity
//! (`DeleteEntity`, `GetEntityCoords`, `SetEntityCoords`, `GetEntityType`...) take peds and
//! objects too (phase 4: `peds.rs`, `objects.rs`). Each call goes to the server's registry
//! (`crate::entities`) through `crate::driving`; documented in `docs/HOSTING.md`, "Vehicles".
//!
//! Names follow FiveM's where one exists. An entity is named by its id (from 1048576, apart
//! from players' ids); a player's ped is the player's id (`GetPlayerPed(id)` is `id`), so
//! `GetEntityCoords` and `SetEntityCoords` take either.

use std::sync::{Arc, Weak};

use romevi_script::mlua::{self, Function, Lua, LuaSerdeExt, Value};
use romevi_session::entity::{Body, ENTITY_BASE, EntityId, Kind, status};
use romevi_session::{DRIVER, PlayerId};

use crate::Shared;
use crate::entities::{Origin, Orphan, Refusal};

pub(super) fn failure(refusal: Refusal) -> mlua::Error {
    mlua::Error::runtime(match refusal {
        Refusal::Unknown => "no such entity",
        Refusal::Taken => "the seat is taken",
        Refusal::Locked => "the vehicle is locked",
        Refusal::Resource => "a resource refused",
        Refusal::Limit => "too many entities",
        Refusal::Absent => "the player is not in the world",
        Refusal::TooFar => "the player is too far",
        Refusal::Seat => "no such seat",
        Refusal::Busy => "the resources are busy",
        Refusal::State => "not a valid state (model, position or number)",
        Refusal::NotYours => "another game populates that part of the streets",
        Refusal::Duplicate => "the streets have it already",
        Refusal::Bucket => "they are in different routing buckets",
    })
}

pub(super) fn server(world: &Weak<Shared>) -> mlua::Result<Arc<Shared>> {
    world
        .upgrade()
        .ok_or_else(|| mlua::Error::runtime("the server is closing"))
}

/// An id that names a shared entity (not a player).
pub(super) fn entity(id: u64) -> Option<EntityId> {
    (id >= u64::from(ENTITY_BASE))
        .then(|| EntityId::new(id))
        .flatten()
}

/// A model as a script gives it to `call`: the game's 64-bit model key (a Lua integer, all its
/// bits, as `GetModelKey` and `GetEntityModel` give it) or the model's name, turned into its key
/// (`romevi_session::natives::model_key`). A 32-bit name hash (`GetHashKey`) is not a model key.
pub(super) fn model(call: &str, value: &Value) -> mlua::Result<u64> {
    let key = match value {
        Value::Integer(key) => Some(*key as u64),
        // Whole numbers a float holds exactly; a key past 2^53 must be an integer.
        Value::Number(key) if key.fract() == 0.0 && key.abs() < 9.0e15 => Some(*key as i64 as u64),
        Value::String(name) => {
            let name = name.to_str()?;
            (!name.is_empty()).then(|| romevi_session::natives::model_key(&name))
        }
        _ => None,
    };
    key.filter(|key| *key != 0).ok_or_else(|| {
        mlua::Error::runtime(format!(
            "{call}: a model's name or its 64-bit key (GetModelKey(name))"
        ))
    })
}

pub(super) fn vector3(lua: &Lua, [x, y, z]: [f32; 3]) -> mlua::Result<Value> {
    let vector3: Function = lua.globals().get("vector3")?;
    vector3.call((x, y, z))
}

/// Install the entity functions in a resource's Lua (after the general API, whose
/// `GetEntityCoords` and `SetEntityCoords` they extend to entities).
pub(super) fn install(name: &str, lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let resource = name.to_owned();
    let w = world.clone();
    globals.set(
        "CreateVehicle",
        lua.create_function(
            move |_, (model, x, y, z, heading): (Value, f32, f32, f32, Option<f32>)| {
                let model = self::model("CreateVehicle", &model)?;
                let body = Body::at([x, y, z], heading.unwrap_or(0.0));
                let id = server(&w)?
                    .create_vehicle(&resource, model, &body)
                    .map_err(failure)?;
                Ok(id.get())
            },
        )?,
    )?;
    let w = world.clone();
    globals.set(
        "DeleteEntity",
        lua.create_function(move |_, id: u64| {
            Ok(entity(id).is_some_and(|id| server(&w).is_ok_and(|s| s.delete_entity(id))))
        })?,
    )?;
    let w = world.clone();
    let player_name: Function = globals.get("GetPlayerName")?;
    globals.set(
        "DoesEntityExist",
        lua.create_function(move |_, id: u64| match entity(id) {
            Some(id) => Ok(server(&w)?.with_entity(id, |_| ()).is_some()),
            None => Ok(!player_name.call::<Value>(id)?.is_nil()),
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetAllVehicles",
        lua.create_function(move |_, ()| {
            Ok(server(&w)?
                .vehicles()
                .into_iter()
                .map(EntityId::get)
                .collect::<Vec<_>>())
        })?,
    )?;
    let w = world.clone();
    let player_name: Function = globals.get("GetPlayerName")?;
    globals.set(
        "GetEntityType",
        lua.create_function(move |_, id: u64| match entity(id) {
            Some(id) => Ok(server(&w)?
                .with_entity(id, |entity| match entity.kind {
                    Kind::Ped => 1,
                    Kind::Vehicle => 2,
                    Kind::Object => 3,
                })
                .unwrap_or(0)),
            None => Ok(if player_name.call::<Value>(id)?.is_nil() {
                0
            } else {
                1
            }),
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetEntityModel",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(0);
            };
            Ok(server(&w)?
                .with_entity(id, |entity| entity.model as i64)
                .unwrap_or(0))
        })?,
    )?;
    // Coordinates: an entity's from the registry, a player's as before.
    let w = world.clone();
    let player_coords: Function = globals.get("GetEntityCoords")?;
    globals.set(
        "GetEntityCoords",
        lua.create_function(move |lua, id: u64| match entity(id) {
            Some(id) => match server(&w)?.with_entity(id, |entity| entity.position()) {
                Some(at) => vector3(lua, at),
                None => Ok(Value::Nil),
            },
            None => player_coords.call(id),
        })?,
    )?;
    let w = world.clone();
    let teleport: Function = globals.get("SetEntityCoords")?;
    globals.set(
        "SetEntityCoords",
        lua.create_function(
            move |_, (id, x, y, z): (u64, f32, f32, f32)| match entity(id) {
                Some(id) => server(&w)?
                    .change_entity(id, |body| body.position = [x, y, z])
                    .map_err(failure),
                None => teleport.call((id, x, y, z)),
            },
        )?,
    )?;
    // The shared streets: a model this resource keeps out of them, or lets back.
    let (w, resource) = (world.clone(), name.to_owned());
    globals.set(
        "SetStreetModelAllowed",
        lua.create_function(move |_, (model, allowed): (Value, bool)| {
            let model = self::model("SetStreetModelAllowed(model, allowed)", &model)?;
            server(&w)?.set_street_model_allowed(&resource, Some(model), allowed);
            Ok(())
        })?,
    )?;
    getters(lua, world)?;
    setters(lua, world)?;
    seats(lua, world)?;
    super::peds::install(name, lua, world)?;
    super::objects::install(name, lua, world)?;
    super::buckets::install(lua, world)?;
    super::entity_api::install(name, lua, world)?;
    Ok(())
}

/// What a vehicle's state reads as.
fn getters(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    type Read = fn(&crate::entities::Entity) -> f64;
    let reads: [(&str, Read); 5] = [
        ("GetEntityHeading", |entity| {
            entity
                .body
                .unpack()
                .map_or(0.0, |body| f64::from(body.heading()))
        }),
        ("GetVehicleEngineHealth", |entity| {
            entity
                .body
                .unpack()
                .map_or(0.0, |body| f64::from(body.engine))
        }),
        ("GetVehicleBodyHealth", |entity| {
            entity
                .body
                .unpack()
                .map_or(0.0, |body| f64::from(body.body))
        }),
        ("GetEntitySpeed", |entity| {
            entity.body.unpack().map_or(0.0, |body| {
                let [x, y, z] = body.velocity;
                f64::from((x * x + y * y + z * z).sqrt())
            })
        }),
        ("GetVehicleDoorLockStatus", |entity| {
            if entity.locked { 2.0 } else { 1.0 }
        }),
    ];
    for (name, read) in reads {
        let w = world.clone();
        globals.set(
            name,
            lua.create_function(move |_, id: u64| {
                let Some(id) = entity(id) else {
                    return Ok(Value::Nil);
                };
                Ok(server(&w)?
                    .with_entity(id, read)
                    .map_or(Value::Nil, Value::Number))
            })?,
        )?;
    }
    let w = world.clone();
    globals.set(
        "GetEntityVelocity",
        lua.create_function(move |lua, id: u64| {
            let velocity = entity(id).and_then(|id| {
                server(&w)
                    .ok()?
                    .with_entity(id, |entity| entity.body.unpack().ok().map(|b| b.velocity))
                    .flatten()
            });
            match velocity {
                Some(v) => vector3(lua, v),
                None => Ok(Value::Nil),
            }
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetIsVehicleEngineRunning",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(false);
            };
            Ok(server(&w)?
                .with_entity(id, |entity| entity.body.flags & status::ENGINE != 0)
                .unwrap_or(false))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "IsVehicleDestroyed",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(false);
            };
            Ok(server(&w)?
                .with_entity(id, |entity| entity.body.flags & status::DESTROYED != 0)
                .unwrap_or(false))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "NetworkGetEntityOwner",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(-1);
            };
            Ok(server(&w)?
                .with_entity(id, |entity| entity.simulator.map_or(-1, |p| p.get() as i64))
                .unwrap_or(-1))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetEntityCreator",
        lua.create_function(move |lua, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(Value::Nil);
            };
            match server(&w)?.with_entity(id, |entity| entity.origin.clone()) {
                Some(Origin::Player(player)) => lua.to_value(&player.get()),
                Some(Origin::Resource(name)) => lua.to_value(&name),
                Some(Origin::Street(_)) | None => Ok(Value::Nil),
            }
        })?,
    )?;
    let w = world.clone();
    // FiveM's numbers: 5 the streets' own (ambient), 7 made on purpose (a resource's or a
    // player's), 0 no such entity.
    globals.set(
        "GetEntityPopulationType",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(0);
            };
            Ok(server(&w)?
                .with_entity(id, |entity| if entity.ambient() { 5 } else { 7 })
                .unwrap_or(0))
        })?,
    )?;
    Ok(())
}

/// Changes to a vehicle's state: the server's word, which its simulating game takes up.
fn setters(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    type Write = fn(&mut Body, f32);
    let writes: [(&str, Write); 3] = [
        ("SetEntityHeading", |body, heading| {
            body.rotation[2] = heading;
        }),
        ("SetVehicleEngineHealth", |body, value| {
            body.engine = value.clamp(-4000.0, 1000.0);
        }),
        ("SetVehicleBodyHealth", |body, value| {
            body.body = value.clamp(0.0, 1000.0);
        }),
    ];
    for (name, write) in writes {
        let w = world.clone();
        globals.set(
            name,
            lua.create_function(move |_, (id, value): (u64, f32)| {
                let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
                if !value.is_finite() {
                    return Err(failure(Refusal::State));
                }
                server(&w)?
                    .change_entity(id, |body| write(body, value))
                    .map_err(failure)
            })?,
        )?;
    }
    let w = world.clone();
    globals.set(
        "SetEntityVelocity",
        lua.create_function(move |_, (id, x, y, z): (u64, f32, f32, f32)| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            server(&w)?
                .change_entity(id, |body| body.velocity = [x, y, z])
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetVehicleEngineOn",
        lua.create_function(move |_, (id, on): (u64, bool)| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            server(&w)?
                .change_entity(id, |body| {
                    if on {
                        body.flags |= status::ENGINE;
                    } else {
                        body.flags &= !status::ENGINE;
                    }
                })
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetVehicleDoorsLocked",
        lua.create_function(move |_, (id, state): (u64, i64)| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            server(&w)?.lock_vehicle(id, state >= 2).map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetEntityOrphanMode",
        lua.create_function(move |_, (id, mode): (u64, i64)| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            let mode = Orphan::from_code(mode)
                .ok_or_else(|| mlua::Error::runtime("orphan mode is 0, 1 or 2"))?;
            server(&w)?.set_orphan(id, mode).map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "WreckVehicle",
        lua.create_function(move |_, id: u64| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            server(&w)?.wreck_vehicle(id).map_err(failure)
        })?,
    )?;
    Ok(())
}

/// Seats: who sits where, and orders to sit or get out.
fn seats(lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    let w = world.clone();
    globals.set(
        "GetPedInVehicleSeat",
        lua.create_function(move |_, (id, seat): (u64, i8)| {
            let Some(id) = entity(id) else {
                return Ok(0);
            };
            Ok(server(&w)?
                .with_entity(id, |entity| entity.seats.get(&seat).map_or(0, |p| p.get()))
                .unwrap_or(0))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetVehiclePedIsIn",
        lua.create_function(move |_, (player, _last): (u64, Option<bool>)| {
            Ok(server(&w)?
                .vehicle_of(PlayerId::new(player))
                .map_or(0, |(id, _)| id.get()))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "GetPedVehicleSeat",
        lua.create_function(move |_, player: u64| {
            Ok(server(&w)?
                .vehicle_of(PlayerId::new(player))
                .map(|(_, seat)| seat))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "SetPedIntoVehicle",
        lua.create_function(move |_, (player, id, seat): (u64, u64, Option<i8>)| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            server(&w)?
                .put_in_vehicle(PlayerId::new(player), id, seat.unwrap_or(DRIVER))
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "TaskLeaveVehicle",
        lua.create_function(move |_, (player, id, _flags): (u64, u64, Option<i64>)| {
            let Some(id) = entity(id) else {
                return Ok(false);
            };
            Ok(server(&w)?.take_out_of_vehicle(PlayerId::new(player), id))
        })?,
    )?;
    Ok(())
}
