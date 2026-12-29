// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `player.CharacterSwitcher` (`romevi-script/src/api/characterswitcher.lua`): the
//! characters a player is offered, added, changed and taken away, and their switcher shown.

use super::player::look::{colours, look};
use crate::resources::gameui::{Primitives, done, with};
use crate::world::gameui::switcher::Character;
use romevi_session::gameui::switcher::Options;
use std::num::NonZeroU16;

use romevi_script::mlua::{self, Lua, Table};

/// A character as `characterswitcher.lua` hands it over; its `skin` is `{ model, pieces, colours,
/// height }`.
fn character(table: &Table) -> mlua::Result<Character> {
    let skin: Option<Table> = table.get("skin")?;
    let look = skin
        .map(|skin| {
            look(skin.get(1)?, skin.get(2)?, skin.get(3)?, skin.get(4)?)
                .map_err(mlua::Error::runtime)
        })
        .transpose()?;
    Ok(Character {
        name: table.get("name")?,
        line: table.get::<Option<String>>("line")?.unwrap_or_default(),
        look,
        locked: table.get("locked")?,
    })
}

/// A character as the Lua file reads it back, its skin in the same shape.
fn read(lua: &Lua, id: &str, character: &Character, current: bool) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("id", id)?;
    table.set("name", character.name.as_str())?;
    table.set("line", character.line.as_str())?;
    table.set("locked", character.locked.as_deref())?;
    table.set("current", current)?;
    if let Some(look) = &character.look {
        let skin = lua.create_table()?;
        skin.set(1, look.model as i64)?;
        skin.set(2, look.pieces.clone())?;
        skin.set(3, colours(look))?;
        skin.set(4, look.height)?;
        table.set("skin", skin)?;
    }
    Ok(table)
}

/// A picture's bytes, none when the script gave none.
type Picture = Option<mlua::String>;

/// `CharacterSwitcher`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    entries(primitives)?;
    showing(primitives)
}

/// The characters: added, changed, taken away, read back, and which one is the player's now.
fn entries(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "switcherAdd",
        |_lua, (player, id, table, picture): (u64, String, Table, Picture), ui, world, resource| {
            let character = character(&table)?;
            let picture = picture.as_ref().map(mlua::String::as_bytes);
            Ok(done(with(ui, world, |registry, _, _| {
                let picture = picture.as_deref();
                registry
                    .switcher
                    .add(player, (resource, &id), character, picture)
            })))
        },
    )?;
    primitives.add(
        "switcherChange",
        |_lua, (player, id, table, picture): (u64, String, Table, Picture), ui, world, resource| {
            let character = character(&table)?;
            let picture = picture.as_ref().map(mlua::String::as_bytes);
            Ok(done(with(ui, world, |registry, _, _| {
                let picture = picture.as_deref();
                registry
                    .switcher
                    .change(player, (resource, &id), character, picture)
            })))
        },
    )?;
    primitives.add(
        "switcherRemove",
        |_lua, (player, id): (u64, Option<String>), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| match &id {
                Some(id) => registry.switcher.remove(player, resource, id),
                None => registry.switcher.clear(player, resource),
            }))
        },
    )?;
    primitives.add(
        "switcherCurrent",
        |_lua, (player, id): (u64, Option<String>), ui, world, resource| {
            Ok(done(with(ui, world, |registry, _, _| {
                let id = id.as_deref();
                registry.switcher.set_current(player, resource, id)
            })))
        },
    )?;
    primitives.add(
        "switcherEntries",
        |lua, player: u64, ui, world, resource| {
            with(ui, world, |registry, _, _| {
                let entries = registry.switcher.entries(player, resource);
                let read = |(id, character, current)| read(lua, id, character, current);
                entries
                    .into_iter()
                    .map(read)
                    .collect::<mlua::Result<Vec<_>>>()
            })
        },
    )
}

/// The switcher shown and taken down, what it shows, and what a player's game can do of it.
fn showing(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "switcherSetOptions",
        |_lua, (player, table): (u64, Table), ui, world, resource| {
            let options = Options {
                name: table.get("name")?,
                line: table.get("line")?,
                counter: table.get("counter")?,
                slots: table.get::<Option<u16>>("slots")?.and_then(NonZeroU16::new),
            };
            with(ui, world, |registry, _, _| {
                registry.switcher.set_options(player, resource, options);
            });
            Ok(())
        },
    )?;
    primitives.add(
        "switcherOptions",
        |lua, player: u64, ui, world, _resource| {
            let options = with(ui, world, |registry, _, _| {
                registry.switcher.options(player)
            });
            let table = lua.create_table()?;
            table.set("name", options.name)?;
            table.set("line", options.line)?;
            table.set("counter", options.counter)?;
            table.set("slots", options.slots.map(NonZeroU16::get))?;
            Ok(table)
        },
    )?;
    primitives.add(
        "switcherSelect",
        |_lua, (player, id): (u64, String), ui, world, resource| {
            Ok(done(with(ui, world, |registry, _, _| {
                registry.switcher.select(player, resource, &id)
            })))
        },
    )?;
    primitives.add("switcherOpen", |_lua, player: u64, ui, world, _resource| {
        Ok(done(with(ui, world, |registry, live, _| {
            registry.switcher.open(live, player)
        })))
    })?;
    primitives.add(
        "switcherClose",
        |_lua, player: u64, ui, world, _resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.switcher.close(player)
            }))
        },
    )?;
    primitives.add(
        "switcherState",
        |_lua, player: u64, ui, world, _resource| {
            Ok(with(ui, world, |registry, _, _| {
                let switcher = &registry.switcher;
                (switcher.is_open(player), switcher.is_supported(player))
            }))
        },
    )
}
