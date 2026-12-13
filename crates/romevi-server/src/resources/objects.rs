//! The script API for shared objects (phase 4): props, doors and pickups a resource creates.
//! Each call goes to the server's registry through `crate::props`; documented in
//! `docs/HOSTING.md`, "Peds and objects".
//!
//! `CreateObject` follows FiveM's arguments (`isNetwork`, `netMissionEntity` and `doorFlag` are
//! accepted and ignored). Doors are FiveM's door system (`AddDoorToSystem` and the
//! `DoorSystem` calls, by a hash the resource picks); pickups have calls of their own, as
//! FiveM's server has none.

use std::sync::Weak;
use std::time::Duration;

use romevi_script::mlua::{self, Lua, Value};
use romevi_session::entity::{Kind, ObjectDetail, Role, object_flag, ped_flag};

use crate::Shared;
use crate::entities::Refusal;

use super::vehicles::{entity, failure, server};

pub(super) fn install(name: &str, lua: &Lua, world: &Weak<Shared>) -> mlua::Result<()> {
    let globals = lua.globals();
    for call in ["CreateObject", "CreateObjectNoOffset"] {
        let resource = name.to_owned();
        let w = world.clone();
        globals.set(
            call,
            lua.create_function(move |_, (model, x, y, z): (Value, f32, f32, f32)| {
                let model = super::vehicles::model(call, &model)?;
                let detail = ObjectDetail::new(Role::Prop, 0);
                let id = server(&w)?
                    .create_object(&resource, model, ([x, y, z], 0.0), detail, None)
                    .map_err(failure)?;
                Ok(id.get())
            })?,
        )?;
    }
    // Doors, FiveM's way: a hash the resource picks names the map's door of a model near a
    // point (`p5`, `scriptDoor` and `isLocal` are accepted and ignored).
    let resource = name.to_owned();
    let w = world.clone();
    globals.set(
        "AddDoorToSystem",
        lua.create_function(
            move |_, (hash, model, x, y, z): (i64, Value, f32, f32, f32)| {
                let model = super::vehicles::model("AddDoorToSystem", &model)?;
                server(&w)?
                    .add_door(&resource, hash as u32, model, [x, y, z])
                    .map_err(failure)?;
                Ok(())
            },
        )?,
    )?;
    let w = world.clone();
    globals.set(
        "RemoveDoorFromSystem",
        lua.create_function(move |_, hash: i64| Ok(server(&w)?.remove_door(hash as u32)))?,
    )?;
    let w = world.clone();
    globals.set(
        "IsDoorRegisteredWithSystem",
        lua.create_function(move |_, hash: i64| {
            Ok(server(&w)?.door_locked(hash as u32).is_some())
        })?,
    )?;
    let resource = name.to_owned();
    let w = world.clone();
    globals.set(
        "CreatePickup",
        lua.create_function(
            move |_, (model, x, y, z, respawn): (Value, f32, f32, f32, Option<f64>)| {
                let model = super::vehicles::model("CreatePickup", &model)?;
                let respawn = match respawn {
                    None => None,
                    Some(seconds) if seconds.is_finite() && seconds > 0.0 => {
                        Some(Duration::from_secs_f64(seconds.min(86_400.0)))
                    }
                    Some(0.0) => None,
                    Some(_) => return Err(failure(Refusal::State)),
                };
                let detail = ObjectDetail::new(Role::Pickup, object_flag::FROZEN);
                let id = server(&w)?
                    .create_object(&resource, model, ([x, y, z], 0.0), detail, respawn)
                    .map_err(failure)?;
                Ok(id.get())
            },
        )?,
    )?;
    let w = world.clone();
    globals.set(
        "GetAllObjects",
        lua.create_function(move |_, ()| {
            Ok(server(&w)?
                .entities_of(Kind::Object)
                .into_iter()
                .map(|id| id.get())
                .collect::<Vec<_>>())
        })?,
    )?;
    // Frozen: a prop nobody simulates, a ped that does not move.
    let w = world.clone();
    globals.set(
        "FreezeEntityPosition",
        lua.create_function(move |_, (id, on): (u64, bool)| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            let shared = server(&w)?;
            match shared.with_entity(id, |e| e.kind) {
                Some(Kind::Object) => shared
                    .set_object_flag(id, None, object_flag::FROZEN, on)
                    .map_err(failure),
                Some(Kind::Ped) => shared
                    .set_ped(id, |ped| {
                        super::peds::flag(&mut ped.flags, ped_flag::FROZEN, on)
                    })
                    .map_err(failure),
                _ => Err(mlua::Error::runtime("only peds and objects can be frozen")),
            }
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "IsEntityPositionFrozen",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(false);
            };
            Ok(server(&w)?
                .with_entity(id, |e| match (e.object(), e.ped()) {
                    (Some(object), _) => object.flags & object_flag::FROZEN != 0,
                    (_, Some(ped)) => ped.flags & ped_flag::FROZEN != 0,
                    _ => false,
                })
                .unwrap_or(false))
        })?,
    )?;
    // A door's state: 0 unlocked, 1 locked (FiveM's first two door states); `requestDoor` and
    // `forceUpdate` are accepted and ignored.
    let w = world.clone();
    globals.set(
        "DoorSystemSetDoorState",
        lua.create_function(move |_, (hash, state): (i64, i64)| {
            if !(0..=1).contains(&state) {
                return Err(mlua::Error::runtime(
                    "a door's state is 0 (unlocked) or 1 (locked)",
                ));
            }
            server(&w)?
                .lock_door(hash as u32, state == 1)
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "DoorSystemGetDoorState",
        lua.create_function(move |_, hash: i64| {
            Ok(server(&w)?.door_locked(hash as u32).map(i64::from))
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "IsPickupAvailable",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(false);
            };
            Ok(server(&w)?
                .with_entity(id, |e| {
                    e.object().is_some_and(|o| {
                        o.role == Role::Pickup && o.flags & object_flag::HIDDEN == 0
                    })
                })
                .unwrap_or(false))
        })?,
    )?;
    Ok(())
}
