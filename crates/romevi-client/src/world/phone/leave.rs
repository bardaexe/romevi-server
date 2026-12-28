// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Leaving the server for another (a switch): the phone shows no server's apps any more.

use romevi_session::phone::Setup;

use super::{clear, tick, with};
use crate::game::Game;

/// Leaving the server for another (a switch): the resources' apps are taken off the phone now
/// (the empty setup shown, as before a server's first), and the orders forgotten.
pub(crate) fn leave(game: &Game) {
    clear();
    super::model::clear();
    tick(game, false, None);
}

/// Whether the phone still shows a server's apps, or the game's store keeps a server's picture.
pub(crate) fn holds() -> bool {
    with(|state| {
        state.pictures_given > 0
            || !state.pictures.is_empty()
            || crate::platform::phone_apps::holds()
            || state
                .applied
                .as_ref()
                .is_some_and(|applied| *applied != Setup::default())
    })
}
