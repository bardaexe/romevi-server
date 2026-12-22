// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `PauseEntry` (`romevi-script/src/api/pauseentry.lua`): entries made,
//! changed, shown to some players or one, and where a player sees one.

use crate::resources::gameui::{Primitives, answer, done, with};
use crate::world::gameui::pause::Entry;
use romevi_script::mlua::{self, Table};

/// An entry of `resource` as `pauseentry.lua` hands it over.
fn entry(resource: &str, table: &Table) -> mlua::Result<Entry> {
    let visible_to: Option<Vec<u64>> = table.get("visibleTo")?;
    Ok(Entry {
        resource: resource.to_owned(),
        label: table.get("label")?,
        pages: table.get("pages")?,
        enabled: table.get("enabled")?,
        enabled_for: Default::default(),
        visible_to: visible_to.map(|players| players.into_iter().collect()),
        in_settings: table.get("inSettings")?,
    })
}

/// `PauseEntry`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "pauseEntryCreate",
        |_lua, table: Table, ui, world, resource| {
            let entry = entry(resource, &table)?;
            Ok(answer(with(ui, world, |registry, _, _| {
                registry.pause.create_entry(entry)
            })))
        },
    )?;
    primitives.add(
        "pauseEntrySet",
        |_lua, (id, table): (u32, Table), ui, world, resource| {
            let entry = entry(resource, &table)?;
            Ok(done(with(ui, world, |registry, _, _| {
                registry.pause.set_entry(id, entry)
            })))
        },
    )?;
    primitives.add(
        "pauseEntryEnableFor",
        |_lua, (id, player, enabled): (u32, u64, Option<bool>), ui, world, resource| {
            Ok(with(ui, world, |registry, _, _| {
                registry
                    .pause
                    .enable_entry_for(resource, id, player, enabled)
            }))
        },
    )?;
    primitives.add("pauseEntryDelete", |_lua, id: u32, ui, world, resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.pause.delete_entry(resource, id)
        }))
    })?;
    primitives.add(
        "pauseEntryPlacement",
        |_lua, (id, player): (u32, u64), ui, world, _resource| {
            Ok(answer(with(ui, world, |registry, _, _| {
                registry.pause.placement(player, id)
            })))
        },
    )
}
