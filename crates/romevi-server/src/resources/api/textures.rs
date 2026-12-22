// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Textures` (`romevi-script/src/api/textures.lua`): the map of the game's
//! textures that show a streamed one instead, kept by the world (`world::textures`) and sent to
//! every game. Each primitive runs the rule under the world's lock and dispatches what it decided
//! after.

use crate::app::Hub;
use crate::resources::assets::Rules;
use romevi_script::mlua::{self, Lua, Value};
use std::sync::{Arc, Weak};

/// Add `Textures`' primitives to resource `name`'s primitives.
pub(in crate::resources) fn primitives(
    name: &str,
    lua: &Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let (hub, owner) = (world.cloned(), name.to_owned());
    table.set(
        "textureReplace",
        lua.create_function(move |_, (original, texture): (i64, String)| {
            Ok(replace(&hub, &owner, original as u64, &texture))
        })?,
    )?;
    let (hub, owner) = (world.cloned(), name.to_owned());
    table.set(
        "textureRestore",
        lua.create_function(move |_, original: i64| Ok(restore(&hub, &owner, original as u64)))?,
    )?;
    let hub = world.cloned();
    table.set(
        "textureReplacement",
        lua.create_function(move |_, original: i64| {
            Ok(shared(&hub).and_then(|shared| {
                shared.world(|world| {
                    world
                        .textures
                        .replacement(original as u64)
                        .map(str::to_owned)
                })
            }))
        })?,
    )?;
    let hub = world.cloned();
    table.set(
        "textureReplacements",
        lua.create_function(move |lua, ()| replacements(lua, &hub))?,
    )?;
    Ok(())
}

/// The server, while it runs.
fn shared(hub: &Option<Weak<Hub>>) -> Option<Arc<Hub>> {
    hub.as_ref().and_then(Weak::upgrade)
}

/// `P.textureReplace(original, texture)`: whether it was taken, and why not.
fn replace(hub: &Option<Weak<Hub>>, owner: &str, original: u64, texture: &str) -> (bool, String) {
    let Some(shared) = shared(hub) else {
        return (false, "there is no server".to_owned());
    };
    let allowed = shared
        .convars
        .read()
        .map(|convars| Rules::from_convars(&convars).replace)
        .unwrap_or_default();
    match shared.world(|world| world.textures.replace(owner, original, texture, allowed)) {
        Ok(decisions) => {
            shared.dispatch(decisions);
            (true, String::new())
        }
        Err(refusal) => (false, refusal.words().to_owned()),
    }
}

/// `P.textureRestore(original)`: whether this resource had replaced it.
fn restore(hub: &Option<Weak<Hub>>, owner: &str, original: u64) -> bool {
    let Some(shared) = shared(hub) else {
        return false;
    };
    match shared.world(|world| world.textures.restore(owner, original)) {
        Some(decisions) => {
            shared.dispatch(decisions);
            true
        }
        None => false,
    }
}

/// `P.textureReplacements()`: `{ { original, texture, resource }, ... }`.
fn replacements(lua: &Lua, hub: &Option<Weak<Hub>>) -> mlua::Result<Value> {
    let list = lua.create_table()?;
    let Some(shared) = shared(hub) else {
        return Ok(Value::Table(list));
    };
    for (at, replacement) in shared
        .world(|world| world.textures.replacements())
        .into_iter()
        .enumerate()
    {
        let entry = lua.create_table()?;
        entry.set("original", replacement.original as i64)?;
        entry.set("texture", replacement.texture)?;
        entry.set("resource", replacement.resource)?;
        list.set(at + 1, entry)?;
    }
    Ok(Value::Table(list))
}
