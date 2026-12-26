// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! DUIs on game models' own screens (`dui:SetOnModelScreen`), the world's side: once a frame,
//! what the game's script render-target natives said (`romevi_game::render_targets`) is read,
//! each put on an entity is matched against the claims by the entity's model ([`follow`]), and
//! the targets are handed to the drawing (`crate::pages::compose::model_screen`), which shows
//! the DUI on the ones confirmed, and the screens to the in-game functions
//! (`crate::platform::model_screen`).
//!
//! With `ROMEVI_SCREENS_TRACE=1` every target and put is logged, with its cells as they came and
//! the entity's model and place: how the in-game checks are run, and how a developer finds which
//! models carry a screen. New, and still needs checking in the game.

mod follow;
mod game;
mod step;
#[cfg(test)]
mod tests;
mod used;

use romevi_game::render_targets;

use crate::game::Game;
use crate::platform::model_screen;
use crate::platform::settings;

pub(crate) use step::{requests, tick};

/// The game's render-target natives checked and detoured, at attach. Whether pages can go on
/// models' screens in this game.
pub(crate) fn install(image: &romevi_game::image::Image) -> bool {
    let outcome = render_targets::install(image);
    for (handler, hooked) in &outcome {
        match hooked {
            render_targets::Hooked::In(entry) => {
                tracing::info!("model screens: {} followed ({entry:?})", handler.name)
            }
            other => tracing::warn!(
                "model screens: {} not followed: {other:?}; its first bytes are {:02X?}",
                handler.name,
                render_targets::entry(image, handler)
            ),
        }
    }
    let supported = render_targets::supported();
    if !supported {
        tracing::warn!(
            "model screens: pages cannot go on the game's models' screens in this game (dui:SetOnModelScreen answers false)"
        );
    }
    model_screen::set_supported(supported);
    render_targets::listen(supported && settings::screens_trace());
    supported
}

/// Undo for a switch: nothing of the game's to give back (a page on a screen goes with its DUI);
/// the targets are forgotten.
pub(crate) fn leave(_: &Game) {
    step::forget();
    render_targets::listen(false);
    model_screen::clear();
}

/// Whether a claim is still held.
pub(crate) fn holds() -> bool {
    model_screen::holds()
}
