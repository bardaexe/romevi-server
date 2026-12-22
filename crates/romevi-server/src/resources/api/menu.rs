// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Menu` (`romevi-script/src/api/menu.lua`): menus opened for a
//! player, their rows changed, closed, and who has one open.

use super::interaction::{AtIn, list};
use crate::resources::gameui::{Primitives, answer, with};
use crate::world::gameui::Anchor;
use romevi_script::mlua::{self, Value};
use romevi_session::gameui::Row;

/// `Menu`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add("menuId", |_lua, (): (), ui, world, _resource| {
        Ok(with(ui, world, |registry, _, _| registry.new_menu_id()))
    })?;
    primitives.add(
        "menuOpen",
        |lua,
         (player, menu, title, rows, highlight, at): (u64, u32, String, Value, u32, Value),
         ui,
         world,
         resource| {
            let rows: Vec<Row> = list(lua, rows)?;
            let at: Option<Anchor> = match at {
                Value::Nil => None,
                at => Some(romevi_script::from_lua::<AtIn>(lua, at)?.into()),
            };
            Ok(answer(with(ui, world, |registry, live, _| {
                registry.open_menu(live, resource, player, menu, &title, rows, highlight, at)
            })))
        },
    )?;
    primitives.add(
        "menuRows",
        |lua, (player, menu, rows): (u64, u32, Value), ui, world, _resource| {
            let rows: Vec<Row> = list(lua, rows)?;
            Ok(with(ui, world, |registry, _, _| {
                registry.menu_rows(player, menu, rows)
            }))
        },
    )?;
    primitives.add(
        "menuClose",
        |_lua, (player, menu, reason): (Option<u64>, u32, String), ui, world, _resource| {
            let reason = match reason.as_str() {
                "deleted" => "deleted",
                _ => "script",
            };
            Ok(with(ui, world, |registry, _, _| {
                registry.close_menu(player, menu, reason)
            }))
        },
    )?;
    primitives.add("menuOf", |_lua, player: u64, ui, world, _resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry
                .menu_of(player)
                .map(|(owner, menu)| (owner.to_owned(), menu))
                .unzip()
        }))
    })?;
    primitives.add("menuPlayers", |_lua, menu: u32, ui, world, _resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.menu_players(menu)
        }))
    })?;
    Ok(())
}
