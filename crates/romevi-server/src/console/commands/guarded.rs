// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own commands a player needs a permission of its own for: `command`, which every
//! admin has, does not cover them in the game, nor in what a script is told of a player.
use super::{OPEN_TO_ADMINS, builtins};
use romevi_script::ace::Aces;

/// Has `permissions` know them, before any script asks.
pub(crate) fn guard(permissions: &Aces) {
    permissions
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .guard(guarded());
}

/// Every name of each of those commands as the object a script asks for, and the object that
/// opens it.
fn guarded() -> impl Iterator<Item = (String, String)> {
    let object = |name: &str| format!("command.{}", name.to_ascii_lowercase());
    builtins()
        .iter()
        .filter(|command| !OPEN_TO_ADMINS.contains(&command.name))
        .flat_map(move |command| {
            let names = command.aliases.iter().chain([&command.name]);
            names.map(move |name| (object(name), object(command.name)))
        })
}
