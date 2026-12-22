// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `PauseMenu` (`romevi-script/src/api/pausemenu.lua`): the game's own
//! entries that resources change, and what a player's game can do of all this.

use crate::resources::gameui::{Primitives, done, with};
use romevi_script::mlua::{self, Table};
use romevi_session::gameui::pause::{GAME_ENTRIES, GameEntry};

/// `PauseMenu`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add("pauseGameNames", |_lua, (): (), _ui, _world, _resource| {
        Ok(GAME_ENTRIES.to_vec())
    })?;
    primitives.add(
        "pauseGameSet",
        |_lua, (name, hidden, label): (String, bool, Option<String>), ui, world, resource| {
            let entry = GameEntry {
                name,
                hidden,
                label,
            };
            Ok(done(with(ui, world, |registry, _, _| {
                registry.pause.set_game_entry(resource, entry)
            })))
        },
    )?;
    primitives.add("pauseGameGet", |lua, name: String, ui, world, _resource| {
        with(ui, world, |registry, _, _| {
            registry.pause.game_entry(&name).cloned()
        })
        .map(|entry| {
            let table: Table = lua.create_table()?;
            table.set("hidden", entry.hidden)?;
            table.set("label", entry.label)?;
            Ok(table)
        })
        .transpose()
    })?;
    primitives.add("pauseGameReset", |_lua, (): (), ui, world, resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.pause.reset_game_entries(resource)
        }))
    })?;
    primitives.add("pauseSupport", |lua, player: u64, ui, world, _resource| {
        let support = with(ui, world, |registry, _, _| registry.pause.support(player));
        let table = lua.create_table()?;
        table.set("entries", support.entries)?;
        table.set("pages", support.pages)?;
        table.set("gameEntries", support.game_entries)?;
        Ok(table)
    })
}
