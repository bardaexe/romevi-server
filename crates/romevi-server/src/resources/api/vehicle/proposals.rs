// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The models players' games may bring in as shared vehicles (`Vehicle.SetProposalAllowed`,
//! `romevi-script/src/api/vehicle.lua`).
use std::sync::Weak;

use romevi_script::mlua;

use crate::app::Hub;

/// Add `P.proposalModel(model, allowed)` to resource `name`'s primitives.
pub(in crate::resources) fn primitives(
    name: &str,
    lua: &mlua::Lua,
    world: Option<&Weak<Hub>>,
) -> mlua::Result<()> {
    let (server, owner) = (world.cloned(), name.to_owned());
    romevi_script::primitives(lua)?.set(
        "proposalModel",
        lua.create_function(move |_, (model, allowed): (i64, bool)| {
            if let Some(shared) = server.as_ref().and_then(Weak::upgrade) {
                shared.set_proposal_allowed(&owner, model as u64, allowed);
            }
            Ok(())
        })?,
    )
}
