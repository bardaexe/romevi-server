//! The script API for shared objects (phase 4): props, doors and pickups a resource creates.
//! Each call goes to the server's registry through `crate::props`; documented in
//! `docs/HOSTING.md`, "Peds and objects".
//!
//! `CreateObject` follows FiveM's arguments (`isNetwork`, `netMissionEntity` and `doorFlag` are
//! accepted and ignored); doors and pickups have calls of their own, as FiveM's server has
//! none.

use std::sync::Weak;
use std::time::Duration;

use romevi_script::mlua::{self, Lua};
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
            lua.create_function(move |_, (model, x, y, z): (i64, f32, f32, f32)| {
                let detail = ObjectDetail {
                    role: Role::Prop,
                    flags: 0,
                };
                let id = server(&w)?
                    .create_object(&resource, model as u64, ([x, y, z], 0.0), detail, None)
                    .map_err(failure)?;
                Ok(id.get())
            })?,
        )?;
    }
    let resource = name.to_owned();
    let w = world.clone();
    globals.set(
        "CreateDoor",
        lua.create_function(
            move |_, (model, x, y, z, locked): (i64, f32, f32, f32, Option<bool>)| {
                let detail = ObjectDetail {
                    role: Role::Door,
                    flags: object_flag::FROZEN
                        | if locked.unwrap_or(false) {
                            object_flag::LOCKED
                        } else {
                            0
                        },
                };
                let id = server(&w)?
                    .create_object(&resource, model as u64, ([x, y, z], 0.0), detail, None)
                    .map_err(failure)?;
                Ok(id.get())
            },
        )?,
    )?;
    let resource = name.to_owned();
    let w = world.clone();
    globals.set(
        "CreatePickup",
        lua.create_function(
            move |_, (model, x, y, z, respawn): (i64, f32, f32, f32, Option<f64>)| {
                let respawn = match respawn {
                    None => None,
                    Some(seconds) if seconds.is_finite() && seconds > 0.0 => {
                        Some(Duration::from_secs_f64(seconds.min(86_400.0)))
                    }
                    Some(0.0) => None,
                    Some(_) => return Err(failure(Refusal::State)),
                };
                let detail = ObjectDetail {
                    role: Role::Pickup,
                    flags: object_flag::FROZEN,
                };
                let id = server(&w)?
                    .create_object(&resource, model as u64, ([x, y, z], 0.0), detail, respawn)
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
    // Doors: 0 unlocked, 1 locked (FiveM's door states).
    let w = world.clone();
    globals.set(
        "DoorSystemSetDoorState",
        lua.create_function(move |_, (id, state): (u64, i64)| {
            let id = entity(id).ok_or_else(|| failure(Refusal::Unknown))?;
            if !(0..=1).contains(&state) {
                return Err(mlua::Error::runtime(
                    "a door's state is 0 (unlocked) or 1 (locked)",
                ));
            }
            server(&w)?
                .set_object_flag(id, Some(Role::Door), object_flag::LOCKED, state == 1)
                .map_err(failure)
        })?,
    )?;
    let w = world.clone();
    globals.set(
        "DoorSystemGetDoorState",
        lua.create_function(move |_, id: u64| {
            let Some(id) = entity(id) else {
                return Ok(None);
            };
            Ok(server(&w)?
                .with_entity(id, |e| {
                    e.object()
                        .filter(|o| o.role == Role::Door)
                        .map(|o| i64::from(o.flags & object_flag::LOCKED != 0))
                })
                .flatten())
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
