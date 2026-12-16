// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Streets` (`romevi-script/src/api/streets.lua`): a model kept out of
//! the shared streets, or let in again (`P.streetModel`). Its hooks are fired by `api/player.rs`.

use crate::app::Hub;
use romevi_script::mlua;
use std::sync::Weak;

/// Add `P.streetModel` to resource `name`'s primitives.
pub(in crate::resources) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let (server, owner) = (world.cloned(), name.to_owned());
    table.set(
        "streetModel",
        lua.create_function(move |_, (model, allowed): (i64, bool)| {
            if let Some(shared) = server.as_ref().and_then(Weak::upgrade) {
                shared.set_street_model_allowed(&owner, Some(model as u64), allowed);
            }
            Ok(true)
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
