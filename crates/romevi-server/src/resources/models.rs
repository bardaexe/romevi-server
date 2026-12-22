// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server knows of models, for the scripts (`romevi-script/src/api/model.lua`): the
//! registry itself is `crate::world::models`.
//!
//! `P.modelFacts(model)` answers `'known'`, `'unknown'` (no game has such a model) or `'asked'`,
//! and asks a game when it is not known yet; `P.modelSize(model)` the box's six numbers;
//! `P.modelBones(model)` the bones' names; `P.modelBone(model, name)` one bone: its place in the
//! list, its name, its parent's name or nil, its offset and its rotation. The last three answer
//! nothing for a model that is not known. `P.turned(offset, rotation)` and `P.bothTurns(outer,
//! inner)`, three numbers each, are the sums of rotations (`romevi_session::turn`).

use std::sync::{Arc, Mutex, MutexGuard};

use romevi_script::Runtime;
use romevi_script::mlua::{self, IntoLuaMulti, Lua, MultiValue, Table};
use romevi_session::turn;

use crate::world::models::{Known, Models};

pub(super) type Shared = Arc<Mutex<Models>>;

pub(super) fn lock(models: &Shared) -> MutexGuard<'_, Models> {
    models.lock().unwrap_or_else(|e| e.into_inner())
}

/// Two vectors, as a script gives and takes them.
type Pair = (f32, f32, f32, f32, f32, f32);

/// The registry, with the primitives of `Model` and of the bones and size of entities on it.
pub(super) fn installed(runtime: &mut Runtime) -> Shared {
    let models = Shared::default();
    let of = Arc::clone(&models);
    runtime.also_configure(move |_, lua| {
        let Ok(primitives) = romevi_script::primitives(lua) else {
            return Ok(());
        };
        whole(lua, &primitives, &of)?;
        bone(lua, &primitives, &of)?;
        turns(lua, &primitives)
    });
    models
}

/// `modelFacts`, `modelSize` and `modelBones`.
fn whole(lua: &Lua, primitives: &Table, models: &Shared) -> mlua::Result<()> {
    let of = Arc::clone(models);
    primitives.set(
        "modelFacts",
        lua.create_function(move |_, model: i64| {
            Ok(match lock(&of).ask(model as u64) {
                Known::Yes => "known",
                Known::NoSuchModel => "unknown",
                Known::Asked => "asked",
            })
        })?,
    )?;
    let of = Arc::clone(models);
    primitives.set(
        "modelSize",
        lua.create_function(move |lua, model: i64| {
            let size = lock(&of).get(model as u64).and_then(|facts| facts.size);
            let Some([[a, b, c], [d, e, f]]) = size else {
                return Ok(MultiValue::new());
            };
            (a, b, c, d, e, f).into_lua_multi(lua)
        })?,
    )?;
    let of = Arc::clone(models);
    primitives.set(
        "modelBones",
        lua.create_function(move |_, model: i64| {
            let models = lock(&of);
            Ok(models.get(model as u64).map(|facts| {
                let names = facts.bones.iter().map(|bone| bone.0.clone());
                names.collect::<Vec<String>>()
            }))
        })?,
    )
}

/// `modelBone`.
fn bone(lua: &Lua, primitives: &Table, models: &Shared) -> mlua::Result<()> {
    let of = Arc::clone(models);
    primitives.set(
        "modelBone",
        lua.create_function(move |lua, (model, name): (i64, String)| {
            let models = lock(&of);
            let model = model as u64;
            let Some((index, bone)) = models.bone(model, &name) else {
                return Ok(MultiValue::new());
            };
            let parent = usize::try_from(bone.1)
                .ok()
                .and_then(|parent| models.get(model)?.bones.get(parent))
                .map(|parent| parent.0.clone());
            let ([x, y, z], [pitch, roll, yaw]) = (bone.2, bone.3);
            (index, bone.0.clone(), parent, x, y, z, pitch, roll, yaw).into_lua_multi(lua)
        })?,
    )
}

/// `turned` and `bothTurns`.
fn turns(lua: &Lua, primitives: &Table) -> mlua::Result<()> {
    primitives.set(
        "turned",
        lua.create_function(|_, (x, y, z, a, b, c): Pair| {
            let [x, y, z] = turn::turned([x, y, z], [a, b, c]);
            Ok((x, y, z))
        })?,
    )?;
    primitives.set(
        "bothTurns",
        lua.create_function(|_, (x, y, z, a, b, c): Pair| {
            let [x, y, z] = turn::both([x, y, z], [a, b, c]);
            Ok((x, y, z))
        })?,
    )
}

#[cfg(test)]
mod tests;
