// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Dialog` (`romevi-script/src/api/dialog.lua`): a question put to a
//! player, and closed.

use super::interaction::list;
use crate::resources::gameui::{Primitives, answer, with};
use romevi_script::mlua::{self, Value};
use std::time::{Duration, Instant};

/// `Dialog`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "dialogAsk",
        |lua,
         (player, title, text, choices, timeout): (u64, String, String, Value, Option<u64>),
         ui,
         world,
         resource| {
            let choices: Vec<String> = list(lua, choices)?;
            Ok(answer(with(ui, world, |registry, live, _| {
                registry.ask(
                    live,
                    Instant::now(),
                    resource,
                    player,
                    &title,
                    &text,
                    &choices,
                    timeout.map(Duration::from_millis),
                )
            })))
        },
    )?;
    primitives.add("dialogClose", |_lua, player: u64, ui, world, _resource| {
        Ok(with(ui, world, |registry, _, _| {
            registry.close_dialog(player)
        }))
    })?;
    Ok(())
}
