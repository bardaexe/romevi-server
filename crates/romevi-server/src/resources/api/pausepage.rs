// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `PausePage` (`romevi-script/src/api/pausepage.lua`): pages made, changed
//! for everyone or for one player, opened, closed and deleted, and the values players gave rows.

use std::time::Instant;

use super::interaction::list;
use crate::resources::gameui::{Primitives, answer, done, pause_limits, with};
use crate::world::gameui::pause::{Change, Page};
use romevi_script::mlua::{self, Lua, Table, Value};

/// A page as `pausepage.lua` hands it over. Lua's empty lists read as maps, so each list is read
/// by itself.
fn page(lua: &Lua, table: &Table) -> mlua::Result<Page> {
    let sections: Vec<Table> = table.get("sections")?;
    let sections = sections
        .into_iter()
        .map(|section| {
            Ok(crate::world::gameui::pause::Section {
                title: section.get("title")?,
                rows: list(lua, section.get("rows")?)?,
            })
        })
        .collect::<mlua::Result<_>>()?;
    Ok(Page {
        title: table.get("title")?,
        description: table.get("description")?,
        back: table.get("back")?,
        sections,
    })
}

/// `PausePage`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    changes(primitives)?;
    values(primitives)?;
    screens(primitives)
}

/// Pages made, changed and deleted.
fn changes(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "pausePageCreate",
        |lua, table: Table, ui, world, resource| {
            let page = page(lua, &table)?;
            Ok(answer(with(ui, world, |registry, _, shared| {
                registry
                    .pause
                    .create_page(resource, page, pause_limits(shared))
            })))
        },
    )?;
    primitives.add(
        "pausePageSet",
        |lua, (id, table): (u32, Table), ui, world, resource| {
            let page = page(lua, &table)?;
            Ok(with(ui, world, |registry, _, _| {
                registry.pause.set_page(resource, id, page)
            }))
        },
    )?;
    primitives.add(
        "pausePageRowFor",
        |lua, (id, player, row, change): (u32, u64, String, Value), ui, world, resource| {
            let change: Option<Change> = romevi_script::from_lua(lua, change)?;
            Ok(with(ui, world, |registry, _, _| {
                registry
                    .pause
                    .set_row_for(resource, id, player, &row, change)
            }))
        },
    )?;
    primitives.add("pausePageDelete", |_lua, id: u32, ui, world, resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.pause.delete_page(resource, id)
        }))
    })
}

/// The values of toggles, sliders and choices.
fn values(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "pausePageValue",
        |_lua, (id, player, row): (u32, u64, String), ui, world, _resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.pause.value(id, player, &row)
            }))
        },
    )?;
    primitives.add(
        "pausePageSetValue",
        |_lua, (id, player, row, value): (u32, Option<u64>, String, u8), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.pause.set_value(resource, id, player, &row, value)
            }))
        },
    )
}

/// Pages on players' screens.
fn screens(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "pausePageOpen",
        |_lua, (id, player): (u32, u64), ui, world, resource| {
            Ok(done(with(ui, world, |registry, live, _| {
                registry
                    .pause
                    .open_page(resource, live, player, id, Instant::now())
            })))
        },
    )?;
    primitives.add(
        "pausePageClose",
        |_lua, (id, player): (u32, Option<u64>), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry.pause.close_page(resource, player, id)
            }))
        },
    )?;
    primitives.add("pausePagePlayers", |_lua, id: u32, ui, world, _resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.pause.open_for(id)
        }))
    })?;
    primitives.add("pausePageOf", |_lua, player: u64, ui, world, resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.pause.open_page_of(resource, player)
        }))
    })
}
