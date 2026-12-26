// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Attaching to the title, on its own thread before its first instruction: the save scope, the host
//! table, the title's input import and the look at what else is in the game.

use super::family::{self, Title};
use super::unjoined;
use crate::platform::host::{self, Role};
use crate::platform::storage;

/// Attach to `title`, unless ROME VI's own game client has.
pub(super) fn attach(title: &Title) {
    if crate::attach::attached() {
        tracing::info!("the game client attached the framework already: it does not host itself");
        return;
    }
    let role = host::current();
    match role {
        Role::Online => tracing::info!("this run was started into a server"),
        Role::Idle => tracing::info!("single player: nothing of the game is changed"),
        Role::Refused => {
            tracing::warn!(
                "a server was chosen, but this run would write to the player's own saves: it does \
                 not join, and nothing of the game is changed"
            );
            unjoined::close_instead(unjoined::Why::OwnSaves);
        }
    }
    save_scope(role);
    let table = super::host::table(title.base as u64, title.size as u64, title.blake3);
    let code = romevi_game::guards::live::at_start(|| crate::attach::attach_from(&table));
    if code != 0 {
        tracing::error!("ROME VI did not attach to the title (code {code})");
        unjoined::close_instead(unjoined::Why::NotStarted);
        return;
    }
    let Some(runtime) = host::other_runtime() else {
        return;
    };
    let Some(family) = family::of(&runtime.description.family) else {
        return;
    };
    // The title's pads, keys and mouse go through ROME VI, which passes all of them on while
    // nothing of its own has them.
    match family.title_input(title) {
        Ok(()) => tracing::info!("input: the title's GameInput import is ROME VI's"),
        Err(error) => tracing::warn!("input: {error}; pads and keys are not held for pages"),
    }
    super::look::look(family, runtime);
    super::companion::run_beside(family, runtime);
}

/// Which saves the game uses, as ROME VI's own game client says it.
fn save_scope(role: Role) {
    let world = crate::platform::settings::server_world().filter(|_| role == Role::Online);
    let scope = match &world {
        Some(world) => storage::parse(1, world.as_bytes()),
        None => storage::parse(0, b""),
    };
    match scope {
        Some(scope) => {
            storage::accept(&scope);
        }
        None => tracing::warn!("the server's world is not a world's id: no save scope"),
    }
}
