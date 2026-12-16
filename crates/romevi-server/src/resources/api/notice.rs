// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's half of `Notice` (`romevi-script/src/api/notice.lua`): notices shown to a
//! player, cleared, and the objective line.

use crate::resources::gameui::{Primitives, done, with};
use romevi_script::mlua;
use std::time::Instant;

/// `Notice`'s primitives in `P.ui`.
pub(in crate::resources) fn primitives(primitives: &Primitives) -> mlua::Result<()> {
    primitives.add(
        "notify",
        |_lua,
         (player, kind, title, text, ms): (u64, String, String, String, Option<u32>),
         ui,
         world,
         _resource| {
            Ok(done(with(ui, world, |registry, live, _| {
                registry.notify(live, Instant::now(), player, &kind, &title, &text, ms)
            })))
        },
    )?;
    primitives.add(
        "clearNotices",
        |_lua, (player, kind): (u64, Option<String>), ui, world, _resource| {
            Ok(done(with(ui, world, |registry, live, _| {
                registry.clear_notices(live, player, kind.as_deref())
            })))
        },
    )?;
    primitives.add(
        "objective",
        |_lua, (player, text): (u64, Option<String>), ui, world, _resource| {
            Ok(done(with(ui, world, |registry, live, _| {
                registry.objective(live, player, text.as_deref())
            })))
        },
    )?;
    Ok(())
}
