// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The in-game API's Lua state: the class files a player's game runs too and their primitives
//! (`api/ingamefunction.lua`).

use super::*;
use crate::runtime::Resource;
use mlua::{MultiValue, Table};
use std::sync::Arc;

/// The class files a player's game runs too: the in-game API (5.2) is built on them and on
/// `ingame/api.lua`.
pub(super) const IN_GAME_FILES: [&str; 5] = [
    "class.lua",
    "handler.lua",
    "hash.lua",
    "json.lua",
    "vectors.lua",
];

/// The in-game API's own file.
pub(super) const IN_GAME_API: &str = include_str!("../ingame/api.lua");
/// The in-game `Dui` class, after the API's own file.
pub(super) const IN_GAME_DUI: &str = include_str!("../ingame/dui.lua");
/// The in-game `ScreenText` group, after the API's own file.
pub(super) const IN_GAME_SCREEN_TEXT: &str = include_str!("../ingame/screentext.lua");
/// The in-game `Gfx` class, after `Dui`.
pub(super) const IN_GAME_GFX: &str = include_str!("../ingame/gfx.lua");
/// The in-game `MapProp` group, after the API's own file.
pub(super) const IN_GAME_MAP_PROP: &str = include_str!("../ingame/mapprop.lua");
/// The in-game `Drivetrain` group, after the API's own file.
pub(super) const IN_GAME_DRIVETRAIN: &str = include_str!("../ingame/drivetrain.lua");

/// The primitives of a resource's Lua state in a player's game, for the in-game API: what the
/// helper needs, JSON, hashes and natives' names. `ingame/game.rs` adds the game's own.
pub(crate) fn install_game(resource: &Resource, name: &str) -> mlua::Result<Table> {
    let lua = &resource.vm.lua;
    let primitives = lua.create_table()?;
    lua.set_named_registry_value(PRIMITIVES, &primitives)?;
    // Every thread of an in-game function may wait; a handler that does is stopped there.
    let waiting = lua.create_table()?;
    let always = lua.create_table()?;
    always.set("__index", lua.create_function(|_, _: MultiValue| Ok(true))?)?;
    waiting.set_metatable(Some(always))?;
    primitives.set("waiting", waiting)?;
    let mark = lua.create_table()?;
    lua.set_named_registry_value(MARK, &mark)?;
    primitives.set("mark", mark)?;
    let hooks = lua.create_table()?;
    lua.set_named_registry_value(HOOKS, &hooks)?;
    primitives.set("hooks", hooks)?;
    primitives.set("name", name)?;
    primitives.set("stopping", false)?;
    primitives.set("quiet", crate::failure::QUIET)?;
    crate::sandbox::give_api_functions(lua, &primitives)?;
    primitives.set("where", lua.create_function(caller)?)?;
    primitives.set("transfer", lua.create_function(|_, _: MultiValue| Ok(()))?)?;
    primitives.set("listen", lua.create_function(|_, _: MultiValue| Ok(()))?)?;
    let state = Arc::clone(&resource.state);
    primitives.set(
        "now",
        lua.create_function(move |_, ()| {
            i64::try_from(lock(&state)?.now.as_millis()).map_err(mlua::Error::external)
        })?,
    )?;
    part(lua, "the core's JSON and hashes", || pure(lua, &primitives))?;
    part(lua, "natives.rs", || {
        crate::natives::common(lua, &primitives)
    })?;
    Ok(primitives)
}

/// Run the in-game API's files in a game's Lua state, then the helper's `finish`.
pub(crate) fn load_game(resource: &Resource) -> mlua::Result<()> {
    let files: Vec<(&'static str, &'static str)> = IN_GAME_FILES
        .iter()
        .filter_map(|wanted| API_FILES.iter().find(|(name, _)| name == wanted).copied())
        .chain([
            ("ingame.lua", IN_GAME_API),
            ("dui.lua", IN_GAME_DUI),
            ("screentext.lua", IN_GAME_SCREEN_TEXT),
            ("gfx.lua", IN_GAME_GFX),
            ("mapprop.lua", IN_GAME_MAP_PROP),
            ("drivetrain.lua", IN_GAME_DRIVETRAIN),
        ])
        .collect();
    load_files(resource, &files)
}
