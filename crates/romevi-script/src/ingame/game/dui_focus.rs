// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's keyboard and mouse for a DUI's page (`dui:SetFocus`, `dui:HasFocus`). What goes
//! out is [`Page::DuiFocus`]; the framework decides who has them, all pages together, and says it
//! each frame.

use super::*;

/// `duiFocus(id, focus, cursor)` and `duiHasFocus(id)` for resource `name`. Each raises with why.
pub(super) fn install(
    lua: &mlua::Lua,
    primitives: &mlua::Table,
    shared: &Arc<Mutex<Shared>>,
    duis: &Arc<Mutex<Duis>>,
    name: &str,
) -> mlua::Result<()> {
    let (out, registry, owner) = (Arc::clone(shared), Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiFocus",
        lua.create_function(move |_, (id, focus, cursor): (u32, bool, bool)| {
            locked(&registry)?
                .may_focus(&owner, id, focus)
                .map_err(|why| mlua::Error::runtime(format!("dui:SetFocus: {why}")))?;
            say(&out, Page::DuiFocus { id, focus, cursor })
        })?,
    )?;
    let (registry, owner) = (Arc::clone(duis), name.to_owned());
    primitives.set(
        "duiHasFocus",
        lua.create_function(move |_, id: u32| {
            let duis = locked(&registry)?;
            if !duis.is_owned(&owner, id) {
                return Err(mlua::Error::runtime("dui:HasFocus: this DUI was deleted"));
            }
            Ok(duis.focused == Some(id))
        })?,
    )
}
