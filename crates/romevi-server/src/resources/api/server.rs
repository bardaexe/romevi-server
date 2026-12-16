// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Server` (`romevi-script/src/api/server.lua`): a setting's value as
//! `Server.GetSetting` reads it (`P.worldSetting`).

use crate::app::Hub;
use romevi_script::mlua;
use std::sync::Weak;

/// Add `P.worldSetting` to a server resource's primitives.
pub(in crate::resources) fn primitives(
    lua: &mlua::Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let table = romevi_script::primitives(lua)?;
    let server = world.cloned();
    table.set(
        "worldSetting",
        lua.create_function(move |_, setting: String| {
            let shared = server.as_ref().and_then(Weak::upgrade);
            Ok(match setting.as_str() {
                "sv_maxclients" => shared.map(|shared| {
                    shared
                        .capacity
                        .load(std::sync::atomic::Ordering::Acquire)
                        .to_string()
                }),
                "sv_hostname" => shared.map(|shared| shared.name()),
                _ => crate::world::default_of(&setting),
            })
        })?,
    )?;
    Ok(())
}
