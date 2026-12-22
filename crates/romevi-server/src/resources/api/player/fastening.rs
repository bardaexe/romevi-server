// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `attachPlayer`, `detachPlayer`, `playerAttachedTo` and `playersAttachedTo`, for
//! `player:AttachTo`, `Detach`, `GetAttachedTo` and `GetAttached`: the world keeps who is fastened
//! to what (`crate::world::fastenings`) and tells every game (`Order::Fastened`). The same for
//! objects and vehicles: `attachEntity`, `detachEntity`, `entityAttachedTo` and `attachedTo`.
use romevi_script::mlua;
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use std::sync::Weak;

use crate::world::fastenings::{Ended, How};

/// The player a script's number names; none for 0 or a number that is no id.
fn player(id: i64) -> Option<PlayerId> {
    u64::try_from(id)
        .ok()
        .filter(|id| *id != 0)
        .map(PlayerId::new)
}

/// `attachPlayer`'s arguments after the player and the target: the bone, the offset, the
/// rotation and whether they collide.
type HowArgs = (u32, f32, f32, f32, f32, f32, f32, bool);

/// The entity a script's number names.
fn shared_entity(id: i64) -> Option<EntityId> {
    u64::try_from(id).ok().and_then(EntityId::new)
}

/// How the script's numbers fasten: a number that is not finite is a mistake in the script.
fn how((bone, ox, oy, oz, rx, ry, rz, collision): HowArgs) -> mlua::Result<How> {
    let (offset, rotation) = ([ox, oy, oz], [rx, ry, rz]);
    if offset
        .iter()
        .chain(&rotation)
        .any(|value| !value.is_finite())
    {
        return Err(mlua::Error::runtime(
            "AttachTo: options.offset and options.rotation must be finite numbers",
        ));
    }
    Ok(How {
        bone,
        offset,
        rotation,
        collision,
    })
}

/// `attachPlayer`'s arguments: the player, the target, then [`HowArgs`].
type AttachArgs = (i64, i64, u32, f32, f32, f32, f32, f32, f32, bool);

/// `attachPlayer`: true, or false and why not.
fn attach(
    hub: &Weak<crate::app::Hub>,
    (id, target, bone, ox, oy, oz, rx, ry, rz, collision): AttachArgs,
) -> mlua::Result<(bool, Option<&'static str>)> {
    let how = how((bone, ox, oy, oz, rx, ry, rz, collision))?;
    let (Some(id), Ok(target), Some(shared)) = (player(id), u64::try_from(target), hub.upgrade())
    else {
        return Ok((false, Some("gone")));
    };
    let requires_spawn = shared.requires_spawn();
    Ok(
        match shared.decide(|world| world.attach_player(id, target, how, requires_spawn)) {
            Ok(()) => (true, None),
            Err(why) => (false, Some(why)),
        },
    )
}

/// Add the primitives of this file to `primitives`; nothing without a world (the tests' hosts).
pub(super) fn primitives(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: Option<&Weak<crate::app::Hub>>,
) -> mlua::Result<()> {
    let Some(world) = world else {
        return Ok(());
    };
    let hub = world.clone();
    primitives.set(
        "attachPlayer",
        lua.create_function(move |_, args: AttachArgs| attach(&hub, args))?,
    )?;
    let hub = world.clone();
    primitives.set(
        "detachPlayer",
        lua.create_function(move |_, id: i64| {
            let Some((id, shared)) = player(id).zip(hub.upgrade()) else {
                return Ok(false);
            };
            let now = std::time::Instant::now();
            Ok(shared
                .decide(|world| world.detach_player(id, Ended::Detached, now).ok_or(()))
                .is_ok())
        })?,
    )?;
    entities(lua, primitives, world)?;
    readers(lua, primitives, world)
}

/// `attachEntity`: true, or false and why not.
fn attach_entity(
    hub: &Weak<crate::app::Hub>,
    (id, target, bone, ox, oy, oz, rx, ry, rz, collision): AttachArgs,
) -> mlua::Result<(bool, Option<&'static str>)> {
    let how = how((bone, ox, oy, oz, rx, ry, rz, collision))?;
    let (Some(id), Ok(target), Some(shared)) =
        (shared_entity(id), u64::try_from(target), hub.upgrade())
    else {
        return Ok((false, Some("gone")));
    };
    let requires_spawn = shared.requires_spawn();
    Ok(
        match shared.decide(|world| world.attach_entity(id, target, how, requires_spawn)) {
            Ok(()) => (true, None),
            Err(why) => (false, Some(why)),
        },
    )
}

/// `attachEntity` and `detachEntity`.
fn entities(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: &Weak<crate::app::Hub>,
) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "attachEntity",
        lua.create_function(move |_, args: AttachArgs| attach_entity(&hub, args))?,
    )?;
    let hub = world.clone();
    primitives.set(
        "detachEntity",
        lua.create_function(move |_, id: i64| {
            let Some((id, shared)) = shared_entity(id).zip(hub.upgrade()) else {
                return Ok(false);
            };
            let now = std::time::Instant::now();
            Ok(shared
                .decide(|world| world.detach_entity(id, Ended::Detached, now).ok_or(()))
                .is_ok())
        })?,
    )
}

/// What something is fastened to, as the Lua side takes it: the target, then how; nothing for
/// none.
fn fastened(lua: &mlua::Lua, to: Option<(u64, How)>) -> mlua::Result<mlua::MultiValue> {
    let Some((target, how)) = to else {
        return Ok(mlua::MultiValue::new());
    };
    let ([ox, oy, oz], [rx, ry, rz]) = (how.offset, how.rotation);
    mlua::IntoLuaMulti::into_lua_multi(
        (target, how.bone, ox, oy, oz, rx, ry, rz, how.collision),
        lua,
    )
}

/// `playerAttachedTo`, `entityAttachedTo` and `playersAttachedTo` (entities among them), also as
/// `attachedTo`.
fn readers(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    world: &Weak<crate::app::Hub>,
) -> mlua::Result<()> {
    let hub = world.clone();
    primitives.set(
        "playerAttachedTo",
        lua.create_function(move |lua, id: i64| {
            let to = player(id)
                .zip(hub.upgrade())
                .and_then(|(id, shared)| shared.world(|world| world.fastened_to(id)));
            fastened(lua, to)
        })?,
    )?;
    let hub = world.clone();
    primitives.set(
        "entityAttachedTo",
        lua.create_function(move |lua, id: i64| {
            let to = shared_entity(id)
                .zip(hub.upgrade())
                .and_then(|(id, shared)| shared.world(|world| world.entity_fastened_to(id)));
            fastened(lua, to)
        })?,
    )?;
    let hub = world.clone();
    let attached = lua.create_function(move |_, target: i64| {
        let Some((target, shared)) = u64::try_from(target).ok().zip(hub.upgrade()) else {
            return Ok(Vec::new());
        };
        Ok(shared.world(|world| world.fastened_from(target)))
    })?;
    primitives.set("playersAttachedTo", attached.clone())?;
    primitives.set("attachedTo", attached)
}
