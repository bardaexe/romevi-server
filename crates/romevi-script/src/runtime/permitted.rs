// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource may ask of players: only what its own manifest names in `permissions`, as that is
//! what each player read before joining. A class calls `P.permitted(where, name)` first; a name the
//! manifest does not have is a script error there, before anything is asked of a game.

use crate::manifest::Manifest;
use crate::runtime::Resource;

/// `P.permitted(where, name)` for `resource`, whose manifest is `manifest`.
pub(crate) fn install(resource: &Resource, manifest: &Manifest) -> mlua::Result<()> {
    let named: Vec<String> = manifest
        .permissions
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    let lua = &resource.vm.lua;
    let primitives = crate::classes::primitives(lua)?;
    let owner: String = primitives.get("name")?;
    crate::classes::part(lua, "permissions", || {
        primitives.set(
            "permitted",
            lua.create_function(move |_, (place, name): (String, String)| {
                if named.contains(&name) {
                    return Ok(());
                }
                Err(mlua::Error::runtime(format!(
                    "{place}: {owner} does not name `{name}` in its manifest's `permissions`"
                )))
            })?,
        )
    })
}
